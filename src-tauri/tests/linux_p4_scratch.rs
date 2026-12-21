#![cfg(target_os="linux")]
use simple_unrealgamesync_lib::{models::WorkspaceConfig,services::p4_executor::{P4Executor,SyncOptions},utils::counting_channel::CountingChannel};
use std::{path::{Path,PathBuf},sync::{Arc,atomic::AtomicU64},time::Duration};
use tokio_util::sync::CancellationToken;
fn fixture(root:&Path,folder:&str,client:&str,user:&str,port:&str)->WorkspaceConfig{
 let path=root.join(folder).canonicalize().unwrap();assert!(path.starts_with(root));
 let config=std::fs::read_to_string(path.join(".p4config")).unwrap();
 assert!(config.lines().any(|s|s==format!("P4PORT={port}")));
 assert!(config.lines().any(|s|s==format!("P4CLIENT={client}")));
 assert!(config.lines().any(|s|s==format!("P4USER={user}")));
 WorkspaceConfig{id:client.into(),name:"Synthetic scratch workspace".into(),root_path:path.to_string_lossy().into(),project_dir:"Game".into(),p4_client:client.into(),p4_user:user.into(),last_sync_cl:None,last_sync_time:None,last_sync_file_count:None,parallel_threads:1,exclusions:vec![],interval_minutes:60}
}
#[tokio::test]
#[ignore="requires explicitly marked local-only P4D scratch fixture"]
async fn native_p4_executor_sync_rollback_audit_cancel(){
 let root=PathBuf::from(std::env::var_os("SUGS_P4_TEST_ROOT").expect("scratch fixture")).canonicalize().unwrap();
 assert_eq!(std::fs::read_to_string(root.join("SCRATCH-MARKER")).unwrap().trim(),"simpleugs-scratch-only");
 assert_eq!(std::env::var("P4CONFIG").unwrap(),".p4config");
 for name in ["P4PORT","P4PASSWD","P4CLIENT","P4USER","P4ENVIRO"]{assert!(std::env::var_os(name).is_none(),"unexpected global setting");}
 for name in ["P4TICKETS","P4TRUST"]{assert!(PathBuf::from(std::env::var_os(name).unwrap()).starts_with(&root));}
 let p4d=root.parent().unwrap().join("p4d");
 let a=fixture(&root,"client A","sugs_a","sugs_a_user",&format!("rsh:{} -r {} -i",p4d.display(),root.join("server").display()));
 let b=fixture(&root,"client B","sugs_b","sugs_b_user",&format!("rsh:{} -r {} -i",p4d.display(),root.join("serverB").display()));
 let slow=fixture(&root,"slow","sugs_a","sugs_a_user",&format!("rsh:{}",root.join("delay-p4-server").display()));
 let e=P4Executor::new();e.check_connectivity(&a).await.unwrap();e.check_connectivity(&b).await.unwrap();
 let aroot=Path::new(&a.root_path);let broot=Path::new(&b.root_path);
 let mut opts=SyncOptions{target_cl:Some("2".into()),parallel_threads:1,exclusions:vec!["Config/Foo.ini".into()],include_engine:false};
 let total=e.dry_run_sync(&a,&opts,CancellationToken::new(),None).await.unwrap();assert!(total>0);let bytes=e.sync_n_total_bytes(&a,&opts).await;assert!(bytes.unwrap_or(0)>0);
 let ch=CountingChannel::new(tauri::ipc::Channel::new(|_|Ok(())));
 e.sync(&a,&ch,CancellationToken::new(),&opts,Arc::new(AtomicU64::new(total)),None,None,bytes).await.unwrap();
 let contents=|p:&str|std::fs::read_to_string(aroot.join(p)).unwrap().trim().to_owned();
 assert_eq!(contents("Game/Config/Foo.ini"),"UPPER");assert_eq!(contents("Game/Config/foo.ini"),"lower2");assert_eq!(contents("Game/Source/Hello World.cpp"),"version2");assert!(!broot.join("Game/Config/foo.ini").exists());
 opts.target_cl=Some("1".into());e.sync(&a,&ch,CancellationToken::new(),&opts,Arc::new(AtomicU64::new(2)),None,None,None).await.unwrap();
 assert_eq!(contents("Game/Config/foo.ini"),"lower");assert_eq!(contents("Game/Source/Hello World.cpp"),"version1");
 // Reproduce manual disk cleanup with have list already pinned to CL 1.
 // A whole included directory and a direct file are absent. An excluded
 // file stays absent, and an existing local modification is not hydrated.
 std::fs::remove_file(aroot.join("Game/Source/Hello World.cpp")).unwrap();
 std::fs::remove_dir(aroot.join("Game/Source")).unwrap();
 std::fs::remove_file(aroot.join("Game/Game.uproject")).unwrap();
 std::fs::remove_file(aroot.join("Game/Config/Foo.ini")).unwrap();
 let p4=root.parent().unwrap().join("p4");
 let cmd=std::process::Command::new(&p4).current_dir(aroot).args(["-s","sync","-n","Game/Source/...@1"]).output().unwrap();
 assert!(cmd.status.success());
 assert!(String::from_utf8_lossy(&cmd.stdout).contains("up-to-date"));
 // Open local edit at the same revision; recovery must preserve both contents
 // and the pending open record.
 assert!(std::process::Command::new(&p4).current_dir(aroot).args(["-s","edit","Game/Config/foo.ini"]).output().unwrap().status.success());
 std::fs::write(aroot.join("Game/Config/foo.ini"),"RECOVERY_OPEN_MARKER").unwrap();
 std::fs::write(aroot.join("Game/Config/untracked.txt"),"UNTRACKED_MARKER").unwrap();
 let (restored,_)=e.sync(&a,&ch,CancellationToken::new(),&opts,Arc::new(AtomicU64::new(0)),None,None,None).await.unwrap();
 assert_eq!(restored,2);
 assert_eq!(contents("Game/Source/Hello World.cpp"),"version1");
 assert_eq!(contents("Game/Game.uproject"),"{}");
 assert!(!aroot.join("Game/Config/Foo.ini").exists());
 assert_eq!(contents("Game/Config/foo.ini"),"RECOVERY_OPEN_MARKER");
 assert_eq!(contents("Game/Config/untracked.txt"),"UNTRACKED_MARKER");
 let opened=std::process::Command::new(&p4).current_dir(aroot).args(["-s","opened","Game/Config/foo.ini"]).output().unwrap();
 assert!(String::from_utf8_lossy(&opened.stdout).contains("#1 - edit"));
 let (no_op,_)=e.sync(&a,&ch,CancellationToken::new(),&opts,Arc::new(AtomicU64::new(0)),None,None,None).await.unwrap();
 assert_eq!(no_op,0);
 // Pending deletion is intentional, not a missing-file repair.
 assert!(std::process::Command::new(&p4).current_dir(aroot).args(["-s","delete","Game/Game.uproject"]).output().unwrap().status.success());
 assert!(!aroot.join("Game/Game.uproject").exists());
 let (deleted_noop,_)=e.sync(&a,&ch,CancellationToken::new(),&opts,Arc::new(AtomicU64::new(0)),None,None,None).await.unwrap();
 assert_eq!(deleted_noop,0);
 assert!(!aroot.join("Game/Game.uproject").exists());
 // Missing opened edit is not recoverable to its unshelved contents.
 // Do not silently pass or replace the missing local edit with depot bytes.
 std::fs::remove_file(aroot.join("Game/Config/foo.ini")).unwrap();
 let lost=e.sync(&a,&ch,CancellationToken::new(),&opts,Arc::new(AtomicU64::new(0)),None,None,None).await;
 assert!(lost.unwrap_err().to_string().contains("opened files are missing locally"));
 assert!(!aroot.join("Game/Config/foo.ini").exists());
 let records=std::process::Command::new(&p4).current_dir(aroot).args(["-s","opened"]).output().unwrap();
 let records=String::from_utf8_lossy(&records.stdout);
 assert!(records.contains("foo.ini#1 - edit"));assert!(records.contains("Game.uproject#1 - delete"));
 assert!(std::process::Command::new(&p4).current_dir(aroot).args(["-s","revert","Game/Game.uproject"]).output().unwrap().status.success());
 // Restore the synthetic marker only to reuse the original audit fixture.
 std::fs::write(aroot.join("Game/Config/foo.ini"),"RECOVERY_OPEN_MARKER").unwrap();
 // Restore only synthetic fixture state for the existing audit regression.
 assert!(std::process::Command::new(&p4).current_dir(aroot).args(["-s","revert","Game/Config/foo.ini"]).output().unwrap().status.success());
 // A move/delete source may be absent while its move/add destination
 // remains present. Verify both within a directory scope.
 assert!(std::process::Command::new(&p4).current_dir(aroot).args(["-s","edit","Game/Source/Hello World.cpp"]).output().unwrap().status.success());
 assert!(std::process::Command::new(&p4).current_dir(aroot).args(["-s","move","Game/Source/Hello World.cpp","Game/Source/Moved.cpp"]).output().unwrap().status.success());
 let (moved_noop,_)=e.sync(&a,&ch,CancellationToken::new(),&opts,Arc::new(AtomicU64::new(0)),None,None,None).await.unwrap();
 assert_eq!(moved_noop,0);
 assert!(!aroot.join("Game/Source/Hello World.cpp").exists());
 assert_eq!(contents("Game/Source/Moved.cpp"),"version1");
 assert!(std::process::Command::new(&p4).current_dir(aroot).args(["-s","revert","Game/Source/..."]).output().unwrap().status.success());
 std::fs::remove_file(aroot.join("Game/Config/untracked.txt")).unwrap();
 assert!(std::process::Command::new(&p4).current_dir(aroot).args(["-s","clean","-d","Game/Config/Foo.ini"]).output().unwrap().status.success());
 let report=e.audit_workspace(&a,CancellationToken::new()).await.unwrap();assert!(report.categories.iter().all(|i|i.count==0));
 opts.target_cl=Some("2".into());e.sync(&a,&ch,CancellationToken::new(),&opts,Arc::new(AtomicU64::new(2)),None,None,None).await.unwrap();
 let p4=root.parent().unwrap().join("p4");assert!(std::process::Command::new(&p4).current_dir(aroot).args(["-s","edit","Game/Config/foo.ini"]).output().unwrap().status.success());
 std::fs::write(aroot.join("Game/Config/foo.ini"),"LOCAL_EDIT_MARKER").unwrap();opts.target_cl=Some("1".into());
 let result=e.sync(&a,&ch,CancellationToken::new(),&opts,Arc::new(AtomicU64::new(2)),None,None,None).await;assert!(result.is_err());assert_eq!(contents("Game/Config/foo.ini"),"LOCAL_EDIT_MARKER");
 let opened=std::process::Command::new(&p4).current_dir(aroot).args(["-s","opened","Game/Config/foo.ini"]).output().unwrap();assert!(String::from_utf8_lossy(&opened.stdout).contains("#2 - edit"));
 let have=std::process::Command::new(&p4).current_dir(aroot).args(["-s","have","Game/Config/foo.ini"]).output().unwrap();assert!(String::from_utf8_lossy(&have.stdout).contains("foo.ini#1"));
 let token=CancellationToken::new();let cancel=token.clone();let marker=root.join("slow/wrapper.pid");assert!(!marker.exists());let marker_copy=marker.clone();
 let stopper=tokio::spawn(async move{let s=tokio::time::timeout(Duration::from_secs(4),async{while !marker_copy.exists(){tokio::time::sleep(Duration::from_millis(25)).await;}}).await;cancel.cancel();s.unwrap();});
 let result=tokio::time::timeout(Duration::from_secs(8),e.audit_workspace(&slow,token)).await.unwrap();assert!(matches!(result,Err(simple_unrealgamesync_lib::error::AppError::Cancelled)));stopper.await.unwrap();
 let pid:u32=std::fs::read_to_string(marker).unwrap().trim().parse().unwrap();
 let proc_path=format!("/proc/{pid}/stat");
 tokio::time::timeout(Duration::from_secs(2),async{
    loop{
      if std::fs::read_to_string(&proc_path).map(|v|v.rsplit_once(')').map(|(_,rest)|rest.trim_start().starts_with('Z')).unwrap_or(false)).unwrap_or(true){break;}
      tokio::time::sleep(Duration::from_millis(25)).await;
    }
 }).await.expect("delayed P4 server process stopped");
 assert!(!root.join("slow/continued").exists());assert!(ch.count()>0);
}
