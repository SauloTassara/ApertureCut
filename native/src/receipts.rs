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
    session:String,
    receipts:BTreeMap<String,Receipt>,
}
impl Default for Ledger { fn default()->Self{Self::new()} }
impl Ledger{
    pub fn new()->Self{Self{journal:None,session:Uuid::new_v4().to_string(),receipts:BTreeMap::new()}}
    pub fn open(path: &std::path::Path) -> std::io::Result<Self> {
        use std::io::{BufRead, BufReader};
        let mut options = std::fs::OpenOptions::new();
        options.read(true).append(true).create(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(path)?;
        file.try_lock()?;
        #[cfg(unix)]
        std::fs::File::open(path.parent().ok_or(std::io::ErrorKind::InvalidInput)?)?.sync_all()?;
        let mut ledger = Self::new();
        for line in BufReader::new(&file).lines() {
            let receipt: Receipt = serde_json::from_str(&line?)?;
            ledger.receipts.insert(receipt.operation_id.clone(), receipt);
        }
        ledger.journal = Some(file);
        Ok(ledger)
    }
    fn record(&mut self, receipt: Receipt) -> std::io::Result<()> {
        use std::io::Write;
        if let Some(file) = &mut self.journal {
            let mut bytes = serde_json::to_vec(&receipt)?;
            bytes.push(b'\n');
            file.write_all(&bytes)?;
            file.sync_all()?;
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
        assert_eq!(ledger.get("finished-id").unwrap().result,Some(json!(42)));
    }
    #[test]fn revisions_are_session_bound(){
        let state=json!({"sequence":1});
        let l=Ledger::new();let other=Ledger::new();
        assert_eq!(l.revision(&state),l.revision(&state));
        assert_ne!(l.revision(&state),other.revision(&state));
        assert_ne!(l.revision(&state),l.revision(&json!({"sequence":2})));
    }
}
