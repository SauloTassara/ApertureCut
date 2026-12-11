use serde::{Serialize, Deserialize};
use serde_json::Value;
use std::{fs, path::{Component, Path, PathBuf}};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all="snake_case")]
pub enum Access { Inspect, Project, Full }

#[derive(Debug, Clone)]
pub struct Policy { pub access: Access, roots: Vec<PathBuf> }

const READ: &[&str] = &["command_list","doc_inspect","project_inspect","sequence_inspect",
    "render_frame","render_preview","ui_inspect","ui_elements","ui_screenshot","agent_folders"];
const PROJECT_COMMANDS: &[&str] = &["command.list","project.inspect","sequence.inspect",
    "timeline.place","timeline.trim","timeline.razor","sequence.addEdit","sequence.extract",
    "effects.apply","effects.setParam","effects.addKeyframe","effects.deleteKeyframe",
    "effects.setInterpolation","edit.undo","edit.redo","file.newBin","transcript.inspect",
    "transcript.search","transcript.models","transcript.generate","transcript.select",
    "transcript.extract","transcript.lift","transcript.removePauses","transcript.removeFillers",
    "transcript.createCaptions","jobs.list"];

fn real_without_links(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() || path.components().any(|c| matches!(c,Component::ParentDir|Component::CurDir)) {
        return Err("absolute normalized paths are required".into());
    }
    let mut current=PathBuf::new();
    for part in path.components() {
        current.push(part.as_os_str());
        if matches!(part,Component::Prefix(_)|Component::RootDir) { continue; }
        let metadata=fs::symlink_metadata(&current).map_err(|_| "path is missing or inaccessible")?;
        if metadata.file_type().is_symlink() {return Err("symbolic links are not permitted in project-scoped access".into());}
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x400 != 0 {return Err("reparse points are not permitted".into());}
        }
    }
    fs::canonicalize(path).map_err(|_|"cannot resolve path".into())
}

fn media_extension(p:&Path)->bool{
    let ext=p.extension().and_then(|s|s.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(),"mp4"|"mov"|"mxf"|"mkv"|"avi"|"webm"|"m4v"|"wav"|"flac"|"mp3"|"aac"|"m4a"|"aif"|"aiff"|"png"|"jpg"|"jpeg"|"tif"|"tiff"|"bmp"|"webp"|"gif"|"tga"|"dpx"|"exr"|"srt"|"vtt"|"scc"|"mcc")
}

impl Policy {
    pub fn new(access:Access,roots:Vec<PathBuf>)->Result<Self,String>{
        let mut approved=Vec::new();
        for path in roots {
            let r=real_without_links(&path)?;
            if !r.is_dir() || r.parent().is_none() {return Err("approve a specific directory, not a disk root".into());}
            if !approved.contains(&r){approved.push(r);}
        }
        Ok(Self{access,roots:approved})
    }
    pub fn can_list(&self,name:&str)->bool{
        READ.contains(&name) || match self.access {
            Access::Inspect=>false,
            Access::Project=>matches!(name,"command_run"|"command_batch"|"media_import"),
            Access::Full=>true,
        }
    }
    pub fn read_only(&self,name:&str)->bool{READ.contains(&name)}
    pub fn roots(&self)->&[PathBuf]{&self.roots}
    pub fn existing_media(&self,path:&Path)->Result<PathBuf,String>{
        let p=real_without_links(path)?;
        if !p.is_file() || !media_extension(&p) || !self.roots.iter().any(|r|p.starts_with(r)){
            return Err("media must be a supported file in a locally approved folder".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if fs::metadata(&p).map_err(|_|"cannot inspect media")?.nlink()>1{
                return Err("hard-linked media is not accepted in project-scoped access".into());
            }
        }
        Ok(p)
    }
    pub fn new_output(&self,path:&Path)->Result<PathBuf,String>{
        if path.exists() || fs::symlink_metadata(path).is_ok(){return Err("existing outputs are not overwritten in project-scoped access".into());}
        let parent=path.parent().ok_or("output needs a parent directory")?;
        let parent=real_without_links(parent)?;
        if !self.roots.iter().any(|r|parent.starts_with(r)){return Err("output is outside approved folders".into());}
        let filename=path.file_name().ok_or("missing output filename")?;
        let out=parent.join(filename);
        if !media_extension(&out){return Err("unsupported media output extension".into());}
        Ok(out)
    }
    pub fn validate(&self,name:&str,args:&mut Value)->Result<(),String>{
        if !self.can_list(name){return Err("tool disabled by local operator policy".into());}
        // Export tracking and the atomic batch protocol are shared by all scopes.
        if name=="command_batch" {
            let steps=args.get("steps").and_then(Value::as_array).ok_or("missing command steps")?;
            if steps.is_empty()||steps.len()>50{return Err("batch must contain 1 to 50 operations".into());}
            if steps.iter().any(|s|s["id"]=="file.exportMedia"){return Err("run exports as a separate command_run".into());}
        }
        if self.access==Access::Full {
            if name=="command_run" && args["id"]=="file.exportMedia" {
                if args.get("params").is_none_or(|p|!p.is_object()) {return Err("export requires params".into());}
                args["params"]["wait"]=Value::Bool(true);
            }
            return Ok(());
        }
        if name=="media_import" {self.validate_import(args)?;}
        if name=="command_run" {
            let id=args.get("id").and_then(Value::as_str).ok_or("missing command id")?.to_owned();
            let mut params=args.get("params").cloned().unwrap_or(serde_json::json!({}));
            self.validate_command(&id,&mut params)?;
            args.as_object_mut().ok_or("arguments must be object")?.insert("params".into(),params);
        }
        if name=="command_batch" {
            let steps=args.get_mut("steps").and_then(Value::as_array_mut).ok_or("missing command steps")?;
            if steps.is_empty()||steps.len()>50{return Err("batch must contain 1 to 50 operations".into());}
            for step in steps {
                let id=step.get("id").and_then(Value::as_str).ok_or("missing command id")?.to_owned();
                if id=="file.exportMedia"{return Err("run exports as a separate command_run so terminal results and cancellation are tracked".into());}
                let mut params=step.get("params").cloned().unwrap_or(serde_json::json!({}));
                self.validate_command(&id,&mut params)?;
                step.as_object_mut().ok_or("step must be object")?.insert("params".into(),params);
            }
        }
        Ok(())
    }
    fn validate_import(&self,args:&mut Value)->Result<(),String>{
        if args.get("image_sequence").and_then(Value::as_bool)==Some(true)||args.get("imageSequence").and_then(Value::as_bool)==Some(true){
            return Err("implicit image-sequence expansion requires full local trust".into());
        }
        let paths=args.get_mut("paths").and_then(Value::as_array_mut).ok_or("missing paths")?;
        if paths.is_empty()||paths.len()>100{return Err("import 1 to 100 files per request".into());}
        for p in paths {
            let raw=p.as_str().ok_or("invalid media path")?;
            let actual=self.existing_media(Path::new(raw))?;
            *p=Value::String(actual.to_str().ok_or("invalid Unicode path")?.to_owned());
        }
        args.as_object_mut().ok_or("invalid import parameters")?.insert("apertureExplicitFilesOnly".into(),Value::Bool(true));
        Ok(())
    }
    fn validate_command(&self,id:&str,params:&mut Value)->Result<(),String>{
        if !params.is_object(){return Err("command params must be an object".into());}
        match id {
            "file.import"=>self.validate_import(params),
            "file.exportMedia"=>{
                let p=params.get("path").and_then(Value::as_str).ok_or("explicit export path required")?;
                let actual=self.new_output(Path::new(p))?;
                // Export queue and other path-bearing nested options need a separate audit.
                let o=params.as_object_mut().ok_or("invalid params")?;
                if o.keys().any(|k| !matches!(k.as_str(),"path"|"preset"|"format"|"range"|"start"|"end"|"startSeconds"|"endSeconds"|"sequence"|"captionSidecar"|"wait")){
                    return Err("export contains an option not yet scoped".into());
                }
                if let Some(sidecar)=o.get("captionSidecar")
                    && !sidecar.as_str().is_some_and(|s|matches!(s.to_ascii_lowercase().as_str(),"none"|""|"srt"|"vtt"|"scc"|"mcc")){
                    return Err("captionSidecar must be a supported caption format, not a path or object".into());
                }
                if o.get("wait").is_some_and(|v|v.as_bool()!=Some(true)){
                    return Err("project-scoped exports must wait for a terminal result".into());
                }
                o.insert("path".into(),Value::String(actual.to_str().ok_or("invalid Unicode path")?.to_owned()));
                o.insert("wait".into(),Value::Bool(true));
                // The engine enforces exclusive creation on every actual output.
                o.insert("apertureNoOverwrite".into(),Value::Bool(true));
                Ok(())
            },
            _ if PROJECT_COMMANDS.contains(&id)=>{
                // The curated commands operate on the open project's IDs and timeline.
                // Reject path-like keys recursively. Full mode is an explicit trust decision.
                if contains_path_key(params,0){Err("path-bearing argument not permitted for this command".into())}else{Ok(())}
            },
            _=>Err("command is outside the reviewed project-scoped command set".into())
        }
    }
}
fn contains_path_key(v:&Value,depth:usize)->bool{
    if depth>16{return true;}
    match v{
        Value::Object(m)=>m.iter().any(|(k,v)|{
            let key=k.to_ascii_lowercase();
            ["path","filename","file","directory","folder","url","uri","script","executable","lut"].iter().any(|p|key.contains(p))||contains_path_key(v,depth+1)
        }),
        Value::Array(a)=>a.iter().any(|v|contains_path_key(v,depth+1)),
        _=>false
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use serde_json::json;
    #[test]fn inspect_has_no_mutation_tools(){
        let p=Policy::new(Access::Inspect,vec![]).unwrap();
        assert!(p.can_list("render_frame"));assert!(!p.can_list("command_run"));assert!(!p.can_list("ui_control"));
    }
    #[test]fn project_scope_does_not_allow_generic_ui_or_arbitrary_commands(){
        let p=Policy::new(Access::Project,vec![]).unwrap();
        assert!(p.validate("ui_control",&mut json!({"method":"engine.execute"})).is_err());
        assert!(p.validate("command_run",&mut json!({"id":"file.saveAs","params":{"path":"/tmp/foo"}})).is_err());
        assert!(p.validate("command_run",&mut json!({"id":"timeline.place","params":{"item":1,"seconds":2}})).is_ok());
        assert!(p.validate("command_run",&mut json!({"id":"effects.setParam","params":{"path":"outside"}})).is_err());
    }
    #[test]fn imports_are_scoped_and_exports_no_overwrite(){
        let d=tempfile::tempdir().unwrap();let base=d.path().canonicalize().unwrap();let a=base.join("approved");let b=base.join("approved-other");
        fs::create_dir(&a).unwrap();fs::create_dir(&b).unwrap();
        let inside=a.join("clip.mp4");let outside=b.join("clip.mp4");fs::write(&inside,b"test").unwrap();fs::write(&outside,b"test").unwrap();
        let p=Policy::new(Access::Project,vec![a.clone()]).unwrap();
        assert!(p.existing_media(&inside).is_ok());assert!(p.existing_media(&outside).is_err());
        assert!(p.new_output(&inside).is_err());assert!(p.new_output(&a.join("new.mov")).is_ok());
        assert!(p.new_output(&b.join("new.mov")).is_err());
    }
    #[cfg(unix)]
    #[test]fn symlinks_inside_approved_folders_stay_rejected(){
        use std::os::unix::fs::symlink;
        let d=tempfile::tempdir().unwrap();
        let base=d.path().canonicalize().unwrap();
        let root=base.join("approved");let outside=base.join("outside");
        fs::create_dir(&root).unwrap();fs::create_dir(&outside).unwrap();
        fs::write(outside.join("outside.mp4"),b"synthetic").unwrap();
        fs::write(root.join("inside.mp4"),b"synthetic").unwrap();
        symlink(outside.join("outside.mp4"),root.join("escape.mp4")).unwrap();
        symlink(root.join("inside.mp4"),root.join("alias.mp4")).unwrap();
        symlink(&outside,root.join("escape-dir")).unwrap();
        let p=Policy::new(Access::Project,vec![root.clone()]).unwrap();
        assert!(p.existing_media(&root.join("inside.mp4")).is_ok());
        assert!(p.existing_media(&root.join("escape.mp4")).is_err());
        assert!(p.existing_media(&root.join("alias.mp4")).is_err());
        assert!(p.existing_media(&root.join("escape-dir/outside.mp4")).is_err());
        assert!(p.new_output(&root.join("escape-dir/new.mov")).is_err());
        assert!(Policy::new(Access::Project,vec![root.join("escape-dir")]).is_err());
    }
    #[test]fn guarded_exports_reject_ambiguous_sidecars_and_batches(){
        let dir=tempfile::tempdir().unwrap();
        let root=dir.path().canonicalize().unwrap();
        let p=Policy::new(Access::Project,vec![root.clone()]).unwrap();
        let path=root.join("out.wav");
        for bad in [json!({"path":"outside.srt"}),json!("../../outside"),json!(true)] {
            let mut args=json!({"id":"file.exportMedia","params":{"path":path,"captionSidecar":bad}});
            assert!(p.validate("command_run",&mut args).is_err());
        }
        let mut args=json!({"steps":[{"id":"file.exportMedia","params":{"path":path}}]});
        assert!(p.validate("command_batch",&mut args).is_err());
        let mut args=json!({"id":"file.exportMedia","params":{"path":path,"captionSidecar":"srt"}});
        assert!(p.validate("command_run",&mut args).is_ok());
        assert_eq!(args["params"]["apertureNoOverwrite"],true);
    }
    #[test]fn full_is_explicit_not_implicit(){
        let p=Policy::new(Access::Full,vec![]).unwrap();assert!(p.can_list("ui_control"));
    }
}
