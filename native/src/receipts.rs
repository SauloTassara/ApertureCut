use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest,Sha256};
use std::collections::{BTreeMap,VecDeque};
use uuid::Uuid;

#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
#[serde(rename_all="snake_case")]
pub enum Outcome { Pending, Complete, Unknown }

#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct Receipt {
    pub operation_id:String,
    pub fingerprint:String,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub scope:Option<String>,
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
    _lease: Option<std::fs::File>,
    recent_results: VecDeque<String>,
    reserved_this_session: usize,
    poisoned: bool,
    session:String,
    receipts:BTreeMap<String,Receipt>,
}
impl Default for Ledger { fn default()->Self{Self::new()} }
impl Ledger{
    pub fn new()->Self{Self{journal:None,_lease:None,recent_results:VecDeque::new(),reserved_this_session:0,poisoned:false,session:Uuid::new_v4().to_string(),receipts:BTreeMap::new()}}
    pub fn open(path: &std::path::Path) -> std::io::Result<Self> {
        use std::io::{BufRead, BufReader, Seek, SeekFrom};
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        // Stable lease survives atomic journal replacement. All new versions
        // take it before opening the journal itself.
        let mut lock_name=path.as_os_str().to_os_string();
        lock_name.push(".lock");
        let lease=options.open(std::path::PathBuf::from(lock_name))?;
        lease.try_lock()?;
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
                ledger.remember(receipt);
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
        ledger._lease=Some(lease);
        if committed>8*1024*1024 { ledger.compact(path)?; }
        Ok(ledger)
    }
    // Keep every operation's fingerprint and outcome indefinitely. Bound
    // response bodies independently: forgetting an ID would permit replay.
    fn remember(&mut self, receipt: Receipt) {
        let id=receipt.operation_id.clone();
        self.recent_results.retain(|v|v!=&id);
        if receipt.result.is_some(){self.recent_results.push_back(id.clone());}
        self.receipts.insert(id,receipt);
        while self.recent_results.len()>128{
            if let Some(old)=self.recent_results.pop_front()
                && let Some(r)=self.receipts.get_mut(&old){r.result=None;}
        }
    }

    fn compact(&mut self,path:&std::path::Path)->std::io::Result<()>{
        use std::io::Write;
        let mut name=path.as_os_str().to_os_string();
        name.push(format!(".compact-{}",Uuid::new_v4()));
        let tmp=std::path::PathBuf::from(name);
        let mut options=std::fs::OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(unix)]{
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut next=options.open(&tmp)?;
        let written=(||->std::io::Result<()>{
            next.try_lock()?;
            for receipt in self.receipts.values(){
                serde_json::to_writer(&mut next,receipt)?;
                next.write_all(b"\n")?;
            }
            next.sync_all()
        })();
        if let Err(e)=written{
            drop(next);
            let _=std::fs::remove_file(&tmp);
            return Err(e);
        }
        // Never discard the original on replacement failure (e.g. a Windows
        // filesystem refusing replacement of an open file). Try again next launch.
        if std::fs::rename(&tmp,path).is_err(){
            drop(next);
            let _=std::fs::remove_file(&tmp);
            return Ok(());
        }
        self.journal=Some(next);
        #[cfg(unix)]
        std::fs::File::open(path.parent().ok_or(std::io::ErrorKind::InvalidInput)?)?.sync_all()?;
        Ok(())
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
        self.remember(receipt);
        Ok(())
    }
    pub fn session(&self)->&str{&self.session}
    pub fn revision(&self,state:&Value)->String{format!("{}:{}",self.session,digest(state))}
    pub fn get(&self,id:&str)->Option<Receipt>{self.receipts.get(id).cloned()}
    pub fn reserve(&mut self,id:&str,fingerprint:&str)->Reservation{
        self.reserve_scoped(id,fingerprint,None)
    }
    pub fn reserve_scoped(&mut self,id:&str,fingerprint:&str,scope:Option<String>)->Reservation{
        if let Some(r)=self.receipts.get(id){
            return if r.fingerprint==fingerprint {Reservation::Existing}else{Reservation::Conflict};
        }
        if self.reserved_this_session>=10_000{return Reservation::Full;}
        if self.record(Receipt{operation_id:id.to_owned(),fingerprint:fingerprint.to_owned(),scope,outcome:Outcome::Pending,result:None}).is_err() {return Reservation::StorageError;}
        self.reserved_this_session+=1;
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
        let record=Receipt{operation_id:"torn-operation".into(),fingerprint:"a".into(),scope:None,outcome:Outcome::Pending,result:None};
        std::fs::write(&path,serde_json::to_vec(&record).unwrap()).unwrap();
        let ledger=Ledger::open(&path).unwrap();
        assert!(ledger.get("torn-operation").is_none());
        assert_eq!(std::fs::metadata(&path).unwrap().len(),0);
    }
    #[test]
    fn old_identities_are_retained_even_when_result_cache_is_bounded(){
        let mut l=Ledger::new();
        for i in 0..140{
            let id=format!("operation-{i:04}");
            assert_eq!(l.reserve(&id,"fp"),Reservation::New);
            l.finish(&id,Outcome::Complete,Some(json!(i))).unwrap();
        }
        let old=l.get("operation-0000").unwrap();
        assert_eq!(old.outcome,Outcome::Complete);
        assert!(old.result.is_none());
        assert_eq!(l.reserve("operation-0000","fp"),Reservation::Existing);
        assert_eq!(l.get("operation-0139").unwrap().result,Some(json!(139)));
        assert_eq!(l.recent_results.len(),128);
    }
    #[test]
    fn compaction_keeps_receipts_and_restart_resets_session_capacity(){
        let dir=tempfile::tempdir().unwrap();
        let path=dir.path().join("journal");
        let mut l=Ledger::open(&path).unwrap();
        assert_eq!(l.reserve("pending-op","a"),Reservation::New);
        assert_eq!(l.reserve("complete-op","b"),Reservation::New);
        l.finish("complete-op",Outcome::Complete,Some(json!(42))).unwrap();
        l.reserved_this_session=10_000;
        assert_eq!(l.reserve("new-operation","c"),Reservation::Full);
        l.compact(&path).unwrap();
        assert!(Ledger::open(&path).is_err());
        drop(l);
        let mut l=Ledger::open(&path).unwrap();
        assert_eq!(l.get("pending-op").unwrap().outcome,Outcome::Unknown);
        assert_eq!(l.get("complete-op").unwrap().result,Some(json!(42)));
        assert_eq!(l.reserve("complete-op","b"),Reservation::Existing);
        assert_eq!(l.reserve("new-operation","c"),Reservation::New);
    }
    #[test]fn revisions_are_session_bound(){
        let state=json!({"sequence":1});
        let l=Ledger::new();let other=Ledger::new();
        assert_eq!(l.revision(&state),l.revision(&state));
        assert_ne!(l.revision(&state),other.revision(&state));
        assert_ne!(l.revision(&state),l.revision(&json!({"sequence":2})));
    }
}
