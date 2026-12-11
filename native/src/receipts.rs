use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest,Sha256};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
#[serde(rename_all="snake_case")]
pub enum Outcome { Pending, Complete, Unknown }

#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct Receipt {
    pub operation_id:String,
    pub fingerprint:String,
    pub outcome:Outcome,
    pub result:Option<Value>,
}

#[derive(Debug,PartialEq)]
pub enum Reservation { New, Existing, Conflict, Full, StorageError }

pub fn digest(value:&Value)->String {
    let bytes=serde_json::to_vec(value).unwrap_or_default();
    format!("{:x}",Sha256::digest(bytes))
}
pub struct Ledger {
    journal: Option<std::fs::File>,
    poisoned: bool,
    session:String,
    receipts:BTreeMap<String,Receipt>,
}
impl Default for Ledger { fn default()->Self{Self::new()} }
impl Ledger{
    pub fn new()->Self{Self{journal:None,poisoned:false,session:Uuid::new_v4().to_string(),receipts:BTreeMap::new()}}
    pub fn open(path: &std::path::Path) -> std::io::Result<Self> {
        use std::io::{BufRead, BufReader, Seek, SeekFrom};
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(path)?;
        file.try_lock()?;
        #[cfg(unix)]
        std::fs::File::open(path.parent().ok_or(std::io::ErrorKind::InvalidInput)?)?.sync_all()?;
        let mut ledger = Self::new();
        // A reservation is dispatched only after the newline and sync succeed. A
        // torn final record is uncommitted; preserve every earlier durable record.
        // Corruption in any complete record is a hard failure, not silent recovery.
        let mut committed = 0u64;
        {
            let mut reader = BufReader::new(&file);
            let mut line = Vec::new();
            loop {
                line.clear();
                if reader.read_until(b'\n', &mut line)? == 0 { break; }
                if line.last() != Some(&b'\n') { break; }
                let receipt: Receipt = serde_json::from_slice(&line)?;
                if !valid_id(&receipt.operation_id) {
                    return Err(std::io::Error::other("invalid operation id in journal"));
                }
                committed += line.len() as u64;
                ledger.receipts.insert(receipt.operation_id.clone(), receipt);
            }
        }
        if file.metadata()?.len() != committed {
            file.set_len(committed)?;
            file.sync_all()?;
        }
        file.seek(SeekFrom::End(0))?;
        for receipt in ledger.receipts.values_mut() {
            if receipt.outcome == Outcome::Pending {
                receipt.outcome = Outcome::Unknown;
                receipt.result = None;
            }
        }
        ledger.journal = Some(file);
        Ok(ledger)
    }
    fn record(&mut self, receipt: Receipt) -> std::io::Result<()> {
        use std::io::Write;
        if self.poisoned { return Err(std::io::Error::other("operation journal requires restart and reconciliation")); }
        if let Some(file) = &mut self.journal {
            let mut bytes = serde_json::to_vec(&receipt)?;
            bytes.push(b'\n');
            if let Err(e) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
                // Never append after a possible torn record in this process.
                self.poisoned = true;
                return Err(e);
            }
        }
        self.receipts.insert(receipt.operation_id.clone(), receipt);
        Ok(())
    }
    pub fn session(&self)->&str{&self.session}
    pub fn revision(&self,state:&Value)->String{format!("{}:{}",self.session,digest(state))}
    pub fn get(&self,id:&str)->Option<Receipt>{self.receipts.get(id).cloned()}
    pub fn reserve(&mut self,id:&str,fingerprint:&str)->Reservation{
        if let Some(r)=self.receipts.get(id){
            return if r.fingerprint==fingerprint {Reservation::Existing}else{Reservation::Conflict};
        }
        if self.receipts.len()>=10_000{return Reservation::Full;}
        if self.record(Receipt{operation_id:id.to_owned(),fingerprint:fingerprint.to_owned(),outcome:Outcome::Pending,result:None}).is_err() {return Reservation::StorageError;}
        Reservation::New
    }
    pub fn finish(&mut self,id:&str,outcome:Outcome,result:Option<Value>)->std::io::Result<()>{
        let mut r=self.get(id).ok_or(std::io::ErrorKind::NotFound)?;
        r.outcome=outcome; r.result=result; self.record(r)
    }
}
pub fn valid_id(id:&str)->bool{(8..=128).contains(&id.len())&&id.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'-'|b'_'))}

#[cfg(test)]
mod tests{
    use super::*;
    use serde_json::json;
    #[test]fn same_operation_is_never_dispatched_twice(){
        let mut l=Ledger::new();
        assert_eq!(l.reserve("operation-1","a"),Reservation::New);
        assert_eq!(l.reserve("operation-1","a"),Reservation::Existing);
        assert_eq!(l.reserve("operation-1","b"),Reservation::Conflict);
        l.finish("operation-1",Outcome::Unknown,None).unwrap();
        assert_eq!(l.reserve("operation-1","a"),Reservation::Existing);
        assert_eq!(l.get("operation-1").unwrap().outcome,Outcome::Unknown);
    }
    #[test]
    fn pending_and_completed_survive_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("receipts");
        let mut ledger = Ledger::open(&path).unwrap();
        assert!(Ledger::open(&path).is_err());
        assert_eq!(ledger.reserve("pending-id","a"),Reservation::New);
        assert_eq!(ledger.reserve("finished-id","b"),Reservation::New);
        ledger.finish("finished-id",Outcome::Complete,Some(json!(42))).unwrap();
        drop(ledger);
        let mut ledger = Ledger::open(&path).unwrap();
        assert_eq!(ledger.reserve("pending-id","a"),Reservation::Existing);
        assert_eq!(ledger.get("pending-id").unwrap().outcome,Outcome::Unknown);
        assert_eq!(ledger.get("finished-id").unwrap().result,Some(json!(42)));
    }
    #[test]
    fn torn_tail_preserves_durable_receipts_and_allows_new_records() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal");
        let mut ledger = Ledger::open(&path).unwrap();
        assert_eq!(ledger.reserve("pending-op","fp"),Reservation::New);
        drop(ledger);
        std::fs::OpenOptions::new().append(true).open(&path).unwrap()
            .write_all(b"{\"operation_id\":").unwrap();
        let mut ledger = Ledger::open(&path).unwrap();
        assert_eq!(ledger.get("pending-op").unwrap().outcome,Outcome::Unknown);
        assert_eq!(ledger.reserve("pending-op","fp"),Reservation::Existing);
        assert_eq!(ledger.reserve("another-op","fp2"),Reservation::New);
        drop(ledger);
        assert!(Ledger::open(&path).unwrap().get("another-op").is_some());
    }
    #[test]
    fn complete_corrupt_record_is_not_silently_discarded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal");
        std::fs::write(&path,b"not-json\n").unwrap();
        assert!(Ledger::open(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(),b"not-json\n");
    }
    #[test]
    fn poisoned_journal_cannot_reserve_a_new_operation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal");
        std::fs::write(&path,b"").unwrap();
        let before = std::fs::read(&path).unwrap();
        let mut ledger = Ledger::open(&path).unwrap();
        ledger.poisoned = true;
        assert_eq!(ledger.reserve("new-operation","fingerprint"),Reservation::StorageError);
        assert!(ledger.get("new-operation").is_none());
        drop(ledger);
        assert_eq!(std::fs::read(&path).unwrap(),before);
    }
    #[test]
    fn complete_json_without_commit_newline_is_uncommitted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal");
        let record=Receipt{operation_id:"torn-operation".into(),fingerprint:"a".into(),outcome:Outcome::Pending,result:None};
        std::fs::write(&path,serde_json::to_vec(&record).unwrap()).unwrap();
        let ledger=Ledger::open(&path).unwrap();
        assert!(ledger.get("torn-operation").is_none());
        assert_eq!(std::fs::metadata(&path).unwrap().len(),0);
    }
    #[test]fn revisions_are_session_bound(){
        let state=json!({"sequence":1});
        let l=Ledger::new();let other=Ledger::new();
        assert_eq!(l.revision(&state),l.revision(&state));
        assert_ne!(l.revision(&state),other.revision(&state));
        assert_ne!(l.revision(&state),l.revision(&json!({"sequence":2})));
    }
}
