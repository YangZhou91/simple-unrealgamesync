//! Real P4Executor and GitService with compile-time opt-in fake CLI dependency.
#![cfg(feature="functional-test")]
use serde_json::{Value,json};
use simple_unrealgamesync_lib::{models::WorkspaceConfig,services::{p4_executor::{P4Executor,SyncOptions},git_service::{GitService,TestPullProcessFault},process_manager::ProcessManager,operation_lock::OperationLock},utils::counting_channel::CountingChannel};
use std::{fs,path::{Path,PathBuf},sync::{Arc,Mutex,atomic::AtomicU64},time::Duration};
use tokio_util::sync::CancellationToken;
fn program()->PathBuf{PathBuf::from(env!("CARGO_BIN_EXE_sugs-test-fake-cli"))}
struct Fixture{root:PathBuf,ws:WorkspaceConfig}
impl Fixture{
 fn new(name:&str)->Self{
  let root=std::env::temp_dir().join(format!("sugs mock {name} {}",uuid::Uuid::new_v4()));
  fs::create_dir_all(root.join("Game/Config")).unwrap();fs::create_dir_all(root.join("Game/Source")).unwrap();fs::create_dir_all(root.join("UnrealEngine/.git")).unwrap();
  fs::write(root.join("Game/Game.uproject"),"{}").unwrap();fs::write(root.join("Game/Config/keep.ini"),"included").unwrap();fs::write(root.join("Game/Config/skip.ini"),"excluded").unwrap();
  let ws=WorkspaceConfig{id:format!("example-{name}"),name:"Synthetic workspace".into(),root_path:root.to_string_lossy().into_owned(),project_dir:"Game".into(),p4_client:"ExampleClient".into(),p4_user:"example".into(),last_sync_cl:None,last_sync_time:None,last_sync_file_count:None,parallel_threads:1,exclusions:vec!["Config/skip.ini".into()],interval_minutes:60};
  Self{root,ws}
 }
 fn dir(&self,git:bool)->PathBuf{if git{self.root.join("UnrealEngine")}else{self.root.clone()}}
 fn script(&self,git:bool,calls:Vec<Value>)->PathBuf{
  let dir=self.dir(git).join(".sugs-functional-fixture");fs::create_dir_all(&dir).unwrap();fs::write(dir.join("marker"),"SUGS-SYNTHETIC-ONLY").unwrap();fs::write(dir.join("script.json"),serde_json::to_vec(&calls).unwrap()).unwrap();fs::write(dir.join("next"),"0").unwrap();dir
 }
 fn assert_calls(&self,git:bool,count:usize){
  let dir=self.dir(git).join(".sugs-functional-fixture");assert_eq!(fs::read_to_string(dir.join("next")).unwrap(),count.to_string());let trace=fs::read_to_string(dir.join("trace.jsonl")).unwrap_or_default();
  assert_eq!(trace.lines().count(),count,"unexpected calls: {trace}");
  for line in trace.lines(){let v:Value=serde_json::from_str(line).unwrap();assert_eq!(Path::new(v["cwd"].as_str().unwrap()).canonicalize().unwrap(),self.dir(git).canonicalize().unwrap());}
 }
 fn scope(&self)->Vec<Value>{
  let root=self.ws.root_path.replace('\\', "/");
  vec![
   self.p4(false,&["-ztag","fstat","-m","1","-T","clientFile","UnrealEngine/Game/..."],"warning: UnrealEngine/Game/... - no such file(s).\nexit: 0\n",0),
   self.p4(false,&["-ztag","fstat","-m","1","-T","clientFile","Game/..."],&format!("info1: clientFile {root}/Game/Game.uproject\nexit: 0\n"),0),
   self.p4(false,&["-ztag","fstat","-T","clientFile","Game/*"],&format!("info1: clientFile {root}/Game/Game.uproject\nexit: 0\n"),0),
   self.p4(false,&["-ztag","dirs","-C","-D","Game/*"],"info1: dir //depot/Game/Config\ninfo1: dir //depot/Game/Source\nexit: 0\n",0),
   self.p4(false,&["-ztag","where","//depot/Game/Config/...","//depot/Game/Source/..."],&format!("info1: path {root}/Game/Config/...\ninfo1: path {root}/Game/Source/...\nexit: 0\n"),0),
   self.p4(false,&["-ztag","fstat","-T","clientFile","Game/Config/*"],&format!("info1: clientFile {root}/Game/Config/keep.ini\ninfo1: clientFile {root}/Game/Config/skip.ini\nexit: 0\n"),0),
   self.p4(false,&["-ztag","dirs","-C","-D","Game/Config/*"],"exit: 0\n",0),
  ]
 }
 fn clean(&self, preview:bool, stdout:&str, exit:i32)->Value{
  let mut args=vec!["clean"]; if preview{args.push("-n");}
  args.extend(["-d","-I","Game/Config/keep.ini","Game/Game.uproject","Game/Source/..."]);
  self.p4(false,&args,stdout,exit)
 }
 fn opened_check(&self,stdout:&str)->Value{
  self.p4(false,&["-ztag","fstat","-Ro","-F","^(action=delete | action=move/delete)","-T","clientFile","Game/Config/keep.ini","Game/Game.uproject","Game/Source/..."],stdout,0)
 }
 fn no_opened(&self)->Value{self.opened_check("warning: Game/Source/... - file(s) not opened on this client.\nexit: 0\n")}
 fn no_missing(&self)->Value{self.clean(true,"warning: Game/Source/... - no file(s) to reconcile.\nexit: 0\n",0)}
 fn scoped(&self,call:Value)->Vec<Value>{let mut calls=self.scope();calls.push(call);calls}
 fn p4(&self,progress:bool,args:&[&str],stdout:&str,exit:i32)->Value{
  let mut all:Vec<String>=vec![];if progress{all.push("-I".into());}all.extend(["-s","-C","utf8","-c","ExampleClient","-d"].map(String::from));all.push(self.ws.root_path.clone());all.extend(args.iter().map(|a|a.to_string()));json!({"args":all,"stdout":stdout,"exit":exit})
 }
}
impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.root);}}
fn git(args:&[&str],stdout:&str,stderr:&str,exit:i32)->Value{json!({"args":args,"stdout":stdout,"stderr":stderr,"exit":exit})}
fn events()->(CountingChannel,Arc<Mutex<Vec<Value>>>){let values=Arc::new(Mutex::new(vec![]));let sink=values.clone();let ch=tauri::ipc::Channel::new(move|body|{sink.lock().unwrap().push(body.deserialize::<Value>().unwrap());Ok(())});(CountingChannel::new(ch),values)}
fn has(v:&Mutex<Vec<Value>>,event:&str)->bool{v.lock().unwrap().iter().any(|v|v["event"]==event)}
fn opts(cl:&str)->SyncOptions{SyncOptions{target_cl:Some(cl.into()),parallel_threads:1,exclusions:vec!["Config/skip.ini".into()],include_engine:false}}
const SYNC2:[&str;4]=["sync","Game/Config/keep.ini@2","Game/Game.uproject@2","Game/Source/...@2"];
const SYNC1:[&str;4]=["sync","Game/Config/keep.ini@1","Game/Game.uproject@1","Game/Source/...@1"];
const OK_SYNC:&str="info: //depot/Game/Config/keep.ini#2 - updating Game/Config/keep.ini\nexit: 0\n";
const RECON:[&str;7]=["reconcile","-n","-l","-I","Game/Config/...","Game/Source/...","Game/Game.uproject"];
#[tokio::test] async fn p4_behind_failed_dry_run_is_not_zero(){
 let a=Fixture::new("behind-offline");
 let mut calls=a.scoped(a.p4(false,&["sync","-n",SYNC2[1],SYNC2[2],SYNC2[3]],"error: synthetic server offline\nexit: 1\n",1));
 calls.extend(a.scoped(a.p4(false,&["sync","-n",SYNC2[1],SYNC2[2],SYNC2[3]],"warning: //depot/Game/... - file(s) up-to-date.\nexit: 0\n",0)));
 a.script(false,calls);
 let e=P4Executor::with_test_program(program());let options=opts("2");
 assert!(e.dry_run_sync(&a.ws,&options,CancellationToken::new(),None).await.is_err(),"failed dry-run must not be an up-to-date signal");
 assert_eq!(e.dry_run_sync(&a.ws,&options,CancellationToken::new(),None).await.unwrap(),0);
 a.assert_calls(false,16);
}
#[tokio::test] async fn p4_scope_estimate_isolation(){
 let a=Fixture::new("a");let b=Fixture::new("b");
 let mut calls=vec![a.p4(false,&["info","-s"],"info: synthetic\nexit: 0\n",0)];
 calls.extend(a.scoped(a.p4(false,&["sync","-n",SYNC2[1],SYNC2[2],SYNC2[3]],OK_SYNC,0)));
 calls.extend(a.scoped(a.p4(false,&["sync","-N",SYNC2[1],SYNC2[2],SYNC2[3]],"info: Server network estimates: files added/updated/deleted=0/1/0, bytes added/updated=0/1234\nexit: 0\n",0)));
 calls.extend(a.scoped(a.p4(true,&SYNC2,OK_SYNC,0)));
 calls.push(a.no_missing());calls.push(a.no_opened());a.script(false,calls);
 b.script(false,vec![]);let executor=P4Executor::with_test_program(program());executor.check_connectivity(&a.ws).await.unwrap();
 let options=opts("2");let n=executor.dry_run_sync(&a.ws,&options,CancellationToken::new(),None).await.unwrap();assert_eq!(n,1);let bytes=executor.sync_n_total_bytes(&a.ws,&options).await;assert_eq!(bytes,Some(1234));let(ch,_)=events();let(files,_)=executor.sync(&a.ws,&ch,CancellationToken::new(),&options,Arc::new(AtomicU64::new(n)),None,None,bytes).await.unwrap();assert_eq!(files,1);a.assert_calls(false,27);b.assert_calls(false,0);
}
#[tokio::test] async fn p4_connection_invalid_scope_fail_closed(){
 let a=Fixture::new("offline");a.script(false,vec![a.p4(false,&["info","-s"],"error: synthetic server offline\nexit: 1\n",1)]);let executor=P4Executor::with_test_program(program());assert!(executor.check_connectivity(&a.ws).await.is_err());let mut options=opts("2");options.exclusions=vec!["../outside".into()];assert!(executor.dry_run_sync(&a.ws,&options,CancellationToken::new(),None).await.is_err());a.assert_calls(false,1);
}
#[tokio::test] async fn p4_open_edit_not_changed(){
 let a=Fixture::new("edit");fs::write(a.root.join("Game/Config/keep.ini"),"LOCAL_EDIT_MARKER").unwrap();a.script(false,a.scoped(a.p4(true,&SYNC1,"info: //depot/Game/Config/keep.ini#2 - is opened at a later revision - not changed\nexit: 0\n",0)));let e=P4Executor::with_test_program(program());let(ch,v)=events();assert!(e.sync(&a.ws,&ch,CancellationToken::new(),&opts("1"),Arc::new(AtomicU64::new(1)),None,None,None).await.is_err());assert_eq!(fs::read_to_string(a.root.join("Game/Config/keep.ini")).unwrap(),"LOCAL_EDIT_MARKER");assert!(!has(&v,"syncCompleted"));a.assert_calls(false,8);
}
#[tokio::test] async fn p4_audit_offline_not_clean(){
 let a=Fixture::new("audit");a.script(false,vec![a.p4(false,&RECON,"error: synthetic connection failed\nexit: 1\n",1)]);let e=P4Executor::with_test_program(program());assert!(e.audit_workspace(&a.ws,CancellationToken::new()).await.is_err());a.assert_calls(false,1);
}
#[tokio::test] async fn p4_audit_excluded_map(){
 let a=Fixture::new("map");let mapped=format!("info: -//depot/Game/Source/... //ExampleClient/Game/Source/... {}/Game/Source/...\nexit: 0\n",a.ws.root_path);
 a.script(false,vec![a.p4(false,&RECON,"warning: No file(s) to reconcile.\nexit: 0\n",0),a.p4(false,&["where","Game/Config/...","Game/Source/...","Game/Game.uproject"],&mapped,0),a.p4(false,&["resolve","-n","Game/Config/...","Game/Source/...","Game/Game.uproject"],"warning: No file(s) to resolve.\nexit: 0\n",0),a.p4(false,&["client","-o"],"info: Client: ExampleClient\nexit: 0\n",0)]);
 let e=P4Executor::with_test_program(program());let report=e.audit_workspace(&a.ws,CancellationToken::new()).await.unwrap();let v=serde_json::to_value(report).unwrap();let group=v["categories"].as_array().unwrap().iter().find(|v|v["category"]=="unmapped").unwrap();assert_eq!(group["count"],1);a.assert_calls(false,4);
}
#[tokio::test] async fn p4_rollback_target_and_failure(){
 let a=Fixture::new("rollback");let mut calls=a.scoped(a.p4(true,&SYNC1,OK_SYNC,0));calls.push(a.no_missing());calls.push(a.no_opened());calls.extend(a.scoped(a.p4(true,&SYNC2,"error: synthetic locked\nexit: 1\n",1)));a.script(false,calls);let e=P4Executor::with_test_program(program());let(ch,v)=events();assert!(e.sync(&a.ws,&ch,CancellationToken::new(),&opts("1"),Arc::new(AtomicU64::new(1)),None,None,None).await.is_ok());assert!(e.sync(&a.ws,&ch,CancellationToken::new(),&opts("2"),Arc::new(AtomicU64::new(1)),None,None,None).await.is_err());assert!(!has(&v,"syncCompleted"));a.assert_calls(false,18);
}
async fn wait_started(marker:PathBuf){tokio::time::timeout(Duration::from_secs(5),async{while !marker.exists(){tokio::time::sleep(Duration::from_millis(20)).await;}}).await.expect("mock child started");}
#[tokio::test] async fn p4_cancel_started_child(){
 let a=Fixture::new("cancel");let mut call=a.p4(true,&SYNC2,"",0);call["block"]=json!(true);let dir=a.script(false,a.scoped(call));
 let e=P4Executor::with_test_program(program());let token=CancellationToken::new();let copy=token.clone();let mark=dir.join("started");let stop=tokio::spawn(async move{wait_started(mark).await;copy.cancel();});
 let(ch,_)=events();let r=tokio::time::timeout(Duration::from_secs(12),e.sync(&a.ws,&ch,token,&opts("2"),Arc::new(AtomicU64::new(1)),None,None,None)).await.unwrap();stop.await.unwrap();assert!(matches!(r,Err(simple_unrealgamesync_lib::error::AppError::Cancelled)));assert!(!dir.join("continued").exists());a.assert_calls(false,8);
}
#[tokio::test] async fn p4_missing_directory_and_root_file_are_restored_without_widening(){
 let a=Fixture::new("missing");
 fs::remove_file(a.root.join("Game/Game.uproject")).unwrap();
 fs::remove_dir(a.root.join("Game/Source")).unwrap();
 fs::write(a.root.join("Game/Config/keep.ini"),"LOCAL_MODIFICATION").unwrap();
 fs::remove_file(a.root.join("Game/Config/skip.ini")).unwrap();
 let missing="info: //depot/Game/Game.uproject#1 - refreshing Game/Game.uproject\ninfo: //depot/Game/Source/recover.cpp#1 - refreshing Game/Source/recover.cpp\nexit: 0\n";
 let mut calls=a.scoped(a.p4(true,&SYNC1,"warning: //depot/Game/... - file(s) up-to-date.\nexit: 0\n",0));
 calls.push(a.clean(true,missing,0));
 let mut repair=a.clean(false,missing,0);
 repair["creates"]=json!([{"path":"Game/Game.uproject","content":"{}"},{"path":"Game/Source/recover.cpp","content":"version1"}]);
 calls.push(repair);calls.push(a.no_missing());calls.push(a.no_opened());a.script(false,calls);
 let e=P4Executor::with_test_program(program());let(ch,_)=events();
 let(files,_)=e.sync(&a.ws,&ch,CancellationToken::new(),&opts("1"),Arc::new(AtomicU64::new(0)),None,None,None).await.unwrap();
 assert_eq!(files,2);assert_eq!(fs::read_to_string(a.root.join("Game/Source/recover.cpp")).unwrap(),"version1");
 assert!(a.root.join("Game/Game.uproject").is_file());
 assert!(!a.root.join("Game/Config/skip.ini").exists());
 assert_eq!(fs::read_to_string(a.root.join("Game/Config/keep.ini")).unwrap(),"LOCAL_MODIFICATION");
 a.assert_calls(false,12);
}
#[tokio::test] async fn p4_missing_recovery_not_complete_when_file_still_missing(){
 let a=Fixture::new("still-missing");
 let missing="info: //depot/Game/Source/recover.cpp#1 - refreshing Game/Source/recover.cpp\nexit: 0\n";
 let mut calls=a.scoped(a.p4(true,&SYNC1,"warning: //depot/Game/... - file(s) up-to-date.\nexit: 0\n",0));
 calls.extend([a.clean(true,missing,0),a.clean(false,missing,0),a.clean(true,missing,0)]);a.script(false,calls);
 let e=P4Executor::with_test_program(program());let(ch,v)=events();
 let r=e.sync(&a.ws,&ch,CancellationToken::new(),&opts("1"),Arc::new(AtomicU64::new(0)),None,None,None).await;
 assert!(r.is_err());assert!(!has(&v,"syncCompleted"));a.assert_calls(false,11);
}
#[tokio::test] async fn p4_lost_opened_edit_requires_review(){
 let a=Fixture::new("lost-edit");
 fs::remove_file(a.root.join("Game/Config/keep.ini")).unwrap();
 let mut calls=a.scoped(a.p4(true,&SYNC1,"warning: //depot/Game/... - file(s) up-to-date.\nexit: 0\n",0));
 calls.push(a.no_missing());
 calls.push(a.opened_check(&format!("info1: clientFile {}/Game/Config/keep.ini\nexit: 0\n",a.ws.root_path.replace('\\',"/"))));
 a.script(false,calls);
 let e=P4Executor::with_test_program(program());let(ch,v)=events();
 let result=e.sync(&a.ws,&ch,CancellationToken::new(),&opts("1"),Arc::new(AtomicU64::new(0)),None,None,None).await;
 assert!(result.unwrap_err().to_string().contains("opened files are missing locally"));
 assert!(!a.root.join("Game/Config/keep.ini").exists());
 assert!(!has(&v,"syncCompleted"));a.assert_calls(false,10);
}
#[tokio::test] async fn p4_scope_discovery_error_never_syncs(){
 let a=Fixture::new("scope-error");
 a.script(false,vec![a.p4(false,&["-ztag","fstat","-m","1","-T","clientFile","UnrealEngine/Game/..."],"error: synthetic server failure\nexit: 1\n",1)]);
 let e=P4Executor::with_test_program(program());let(ch,_)=events();
 assert!(e.sync(&a.ws,&ch,CancellationToken::new(),&opts("1"),Arc::new(AtomicU64::new(0)),None,None,None).await.is_err());
 a.assert_calls(false,1);
}
#[tokio::test] async fn p4_missing_recovery_failure_and_cancel_do_not_succeed(){
 let a=Fixture::new("recovery-failure");
 let missing="info: //depot/Game/Source/recover.cpp#1 - refreshing Game/Source/recover.cpp\nexit: 0\n";
 let mut calls=a.scoped(a.p4(true,&SYNC1,"warning: //depot/Game/... - file(s) up-to-date.\nexit: 0\n",0));
 calls.extend([a.clean(true,missing,0),a.clean(false,"error: synthetic disk full\nexit: 1\n",1)]);a.script(false,calls);
 let e=P4Executor::with_test_program(program());let(ch,_)=events();
 assert!(e.sync(&a.ws,&ch,CancellationToken::new(),&opts("1"),Arc::new(AtomicU64::new(0)),None,None,None).await.is_err());
 a.assert_calls(false,10);
 let b=Fixture::new("recovery-cancel");
 let mut calls=b.scoped(b.p4(true,&SYNC1,"warning: //depot/Game/... - file(s) up-to-date.\nexit: 0\n",0));
 calls.push(b.clean(true,missing,0));
 let mut blocked=b.clean(false,"",0);blocked["block"]=json!(true);calls.push(blocked);
 let dir=b.script(false,calls);let token=CancellationToken::new();let copy=token.clone();let marker=dir.join("started");
 let stopper=tokio::spawn(async move {wait_started(marker).await;copy.cancel();});
 let r=tokio::time::timeout(Duration::from_secs(12),e.sync(&b.ws,&ch,token,&opts("1"),Arc::new(AtomicU64::new(0)),None,None,None)).await.unwrap();
 stopper.await.unwrap();assert!(matches!(r,Err(simple_unrealgamesync_lib::error::AppError::Cancelled)));
 assert!(!dir.join("continued").exists());b.assert_calls(false,10);
}
#[tokio::test] async fn p4_scope_out_of_workspace_mapping_is_rejected(){
 let a=Fixture::new("scope-map-outside");
 let mut calls=a.scope();calls.truncate(4);
 calls.push(a.p4(false,&["-ztag","where","//depot/Game/Config/...","//depot/Game/Source/..."],"info1: path /outside/Game/Config/...\ninfo1: path /outside/Game/Source/...\nexit: 0\n",0));
 a.script(false,calls);let e=P4Executor::with_test_program(program());let(ch,_)=events();
 assert!(e.sync(&a.ws,&ch,CancellationToken::new(),&opts("1"),Arc::new(AtomicU64::new(0)),None,None,None).await.is_err());
 a.assert_calls(false,5);
}
fn git_service()->(Arc<GitService>,Arc<OperationLock>){let lock=Arc::new(OperationLock::new());(Arc::new(GitService::with_test_program(Arc::new(ProcessManager::new()),lock.clone(),program())),lock)}
fn stash()->Value{git(&["stash","--include-untracked"],"Saved working directory\n","",0)}
fn pull(exit:i32)->Value{git(&["pull","--ff-only","--progress"],"","",exit)}
fn pop(exit:i32)->Value{git(&["stash","pop"],"","",exit)}
#[tokio::test] async fn git_status_stash_pull_restore(){
 let a=Fixture::new("git");a.script(true,vec![git(&["rev-parse","--abbrev-ref","HEAD"],"main\n","",0),git(&["rev-parse","--short","HEAD"],"a1b2c3d\n","",0),git(&["remote"],"origin\n","",0),git(&["fetch","origin"],"","",0),git(&["rev-list","--left-right","--count","HEAD...origin/main"],"2\t3\n","",0),stash(),pull(0),pop(0)]);let(g,lock)=git_service();let status=g.status(&a.ws).await.unwrap();assert_eq!((status.branch.as_str(),status.ahead,status.behind),("main",2,3));let(ch,v)=events();g.pull(&a.ws,&ch).await.unwrap();assert!(has(&v,"syncCompleted"));assert!(!has(&v,"syncFailed"));assert!(lock.current().is_none());a.assert_calls(true,8);
}
async fn git_result(calls:Vec<Value>,success:bool,n:usize){let a=Fixture::new("gitcase");a.script(true,calls);let(g,lock)=git_service();let(ch,v)=events();assert_eq!(g.pull(&a.ws,&ch).await.is_ok(),success);assert_eq!(has(&v,"syncCompleted"),success);assert_eq!(has(&v,"syncFailed"),!success);assert!(lock.current().is_none());a.assert_calls(true,n);}
#[tokio::test]
async fn git_status_failed_fetch_is_not_current_and_recovers() {
 let a=Fixture::new("git-fetch-offline");
 let status=|| vec![git(&["rev-parse","--abbrev-ref","HEAD"],"main\n","",0),
   git(&["rev-parse","--short","HEAD"],"a1b2c3d\n","",0),git(&["remote"],"origin\n","",0)];
 let mut calls=status();
 calls.push(git(&["fetch","origin"],"","fatal: synthetic remote unavailable",128));
 calls.extend(status());
 calls.push(git(&["fetch","origin"],"","",0));
 calls.push(git(&["rev-list","--left-right","--count","HEAD...origin/main"],"0\t4\n","",0));
 a.script(true,calls);
 let(g,_)=git_service();
 assert!(g.status(&a.ws).await.is_err(),"offline status was reported as current");
 assert_eq!(g.status(&a.ws).await.unwrap().behind,4);
 a.assert_calls(true,9);
}
#[tokio::test]
async fn git_status_bad_revision_count_is_not_current() {
 for call in [
   git(&["rev-list","--left-right","--count","HEAD...origin/main"],"","fatal: unknown revision",128),
   git(&["rev-list","--left-right","--count","HEAD...origin/main"],"garbage","",0)
 ] {
   let a=Fixture::new("git-count");
   a.script(true,vec![git(&["rev-parse","--abbrev-ref","HEAD"],"main\n","",0),
     git(&["rev-parse","--short","HEAD"],"a1b2c3d\n","",0),git(&["remote"],"origin\n","",0),
     git(&["fetch","origin"],"","",0),call]);
   let(g,_)=git_service();assert!(g.status(&a.ws).await.is_err());a.assert_calls(true,5);
 }
}
#[tokio::test]
async fn git_pull_process_failures_restore_stash_and_emit_failure() {
 for (fault, calls) in [
  (TestPullProcessFault::Spawn, vec![stash(),pop(0)]),
  (TestPullProcessFault::Wait, vec![stash(),pull(0),pop(0)])
 ] {
   let a=Fixture::new("git-process");
   let n=calls.len();a.script(true,calls);
   let lock=Arc::new(OperationLock::new());
   let g=GitService::with_test_program(Arc::new(ProcessManager::new()),lock.clone(),program())
     .with_test_pull_process_fault(fault);
   let(ch,v)=events();
   assert!(g.pull(&a.ws,&ch).await.is_err());
   assert!(has(&v,"syncFailed"));assert!(!has(&v,"syncCompleted"));
   assert!(lock.current().is_none());a.assert_calls(true,n);
 }
}
#[tokio::test]
async fn git_failed_spawn_when_stash_recovery_fails_never_claims_success() {
 let a=Fixture::new("git-process-recovery");a.script(true,vec![stash(),pop(1)]);
 let lock=Arc::new(OperationLock::new());
 let g=GitService::with_test_program(Arc::new(ProcessManager::new()),lock.clone(),program())
   .with_test_pull_process_fault(TestPullProcessFault::Spawn);
 let(ch,v)=events();let error=g.pull(&a.ws,&ch).await.unwrap_err().to_string();
 assert!(error.contains("Local changes need recovery"));assert!(has(&v,"syncFailed"));
 assert!(!has(&v,"syncCompleted"));assert!(lock.current().is_none());a.assert_calls(true,2);
}
#[tokio::test]
async fn git_pull_can_succeed_while_generator_fails() {
 let a=Fixture::new("git-gen-failure");
 a.script(true,vec![git(&["stash","--include-untracked"],"No local changes to save\n","",0),pull(0)]);
 let script=simple_unrealgamesync_lib::services::platform::project_script(&a.root);
 #[cfg(target_os="windows")]
 fs::write(&script,"@echo off\r\n>generation.marker echo ran\r\nexit /b 7\r\n").unwrap();
 #[cfg(not(target_os="windows"))]
 fs::write(&script,"#!/bin/sh\nprintf ran > generation.marker\nexit 7\n").unwrap();
 let(g,lock)=git_service();
 let(ch,v)=events();
 assert!(g.pull(&a.ws,&ch).await.is_err());
 assert!(a.dir(true).join("generation.marker").is_file(),"synthetic generator did not execute");
 assert!(v.lock().unwrap().iter().any(|event|event["event"]=="syncFailed" && event["data"]["step"]=="genProject"));
 assert!(!has(&v,"syncCompleted"));assert!(lock.current().is_none());a.assert_calls(true,2);
}
#[tokio::test]async fn git_failed_pull_restores(){git_result(vec![stash(),pull(1),pop(0)],false,3).await;}
#[tokio::test]async fn git_stash_failure_no_pull(){git_result(vec![git(&["stash","--include-untracked"],"","fatal: fixture stash failure",1)],false,1).await;}
#[tokio::test]async fn git_ambiguous_stash_no_pop(){git_result(vec![git(&["stash","--include-untracked"],"","",0)],false,1).await;}
#[tokio::test]async fn git_pop_conflict_no_success(){git_result(vec![stash(),pull(0),pop(1)],false,3).await;}
#[tokio::test]async fn git_clean_no_old_pop(){git_result(vec![git(&["stash","--include-untracked"],"No local changes to save\n","",0),pull(0)],true,2).await;}
#[tokio::test]async fn git_cancel_restore(){
 let a=Fixture::new("git-cancel");let mut call=pull(0);call["block"]=json!(true);let dir=a.script(true,vec![stash(),call,pop(0)]);let(g,lock)=git_service();let stop=g.clone();let marker=dir.join("started");let task=tokio::spawn(async move{wait_started(marker).await;stop.cancel().await.unwrap();});let(ch,v)=events();tokio::time::timeout(Duration::from_secs(12),g.pull(&a.ws,&ch)).await.unwrap().unwrap();task.await.unwrap();assert!(has(&v,"syncCancelled"));assert!(!has(&v,"syncCompleted"));assert!(lock.current().is_none());assert!(!dir.join("continued").exists());a.assert_calls(true,3);
}
#[test]fn fake_rejects_unknown(){let a=Fixture::new("negative");a.script(true,vec![git(&["status"],"","",0)]);let bad=std::process::Command::new(program()).arg("pull").current_dir(a.dir(true)).output().unwrap();assert_eq!(bad.status.code(),Some(97));let missing=std::process::Command::new(program()).arg("status").current_dir(a.root.join("Game")).output().unwrap();assert_eq!(missing.status.code(),Some(97));}
