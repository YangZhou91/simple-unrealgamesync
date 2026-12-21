//! Resolve literal P4 file specs without widening an exclusion.
use std::{fs, path::Path};

pub(crate) fn compare(s: &str) -> String {
    let s = s.replace('\\', "/");
    if cfg!(windows) { s.to_lowercase() } else { s }
}

pub(crate) fn safe_relative(s: &str) -> Option<String> {
    let s = s.replace('\\', "/");
    if s.is_empty() || s.chars().any(char::is_control) || s.contains(':') || s.split('/').any(|x| x.is_empty() || x=="." || x==".." || x=="...") {
        None
    } else { Some(s) }
}

pub(crate) fn literal(s: &str, dir: bool) -> Option<String> {
    if s.split('/').any(|x| x.contains("...")) { return None; }
    let mut out = s.replace('%', "%25").replace('@', "%40").replace('#', "%23").replace('*', "%2A");
    if dir { out.push_str("/..."); }
    if out.starts_with('-') { out.insert_str(0, "./"); }
    Some(out)
}

fn list(path: &Path) -> Option<Vec<fs::DirEntry>> {
    let mut entries: Vec<_> = fs::read_dir(path).ok()?.collect::<Result<_,_>>().ok()?;
    entries.sort_by_key(|e| e.file_name());
    Some(entries)
}

fn walk_project(path: &Path, prefix: &str, relative: &str, exclusions: &[String], output: &mut Vec<String>) -> Option<()> {
    for entry in list(path)? {
        let name=entry.file_name().into_string().ok()?;
        let rel=if relative.is_empty(){name.clone()}else{format!("{relative}/{name}")};
        let comparison=compare(&rel);
        if exclusions.iter().any(|e| e==&comparison) { continue; }
        let kind=entry.file_type().ok()?;
        if kind.is_symlink() { continue; }
        let scoped=format!("{prefix}/{rel}");
        let nested=exclusions.iter().any(|e| e.starts_with(&format!("{comparison}/")));
        if nested {
            if !kind.is_dir(){return None;}
            walk_project(&entry.path(),prefix,&rel,exclusions,output)?;
        } else if kind.is_dir() || kind.is_file() {
            output.push(literal(&scoped,kind.is_dir())?);
        }
    }
    Some(())
}
fn resolve_inner(root: &Path, project: &str, exclusions: &[String], workspace_scope: bool)->Option<Vec<String>>{
    let project=safe_relative(project)?;
    let excluded:Vec<String>=exclusions.iter().map(|s|safe_relative(s).map(|s|compare(&s))).collect::<Option<_>>()?;
    let candidates=[root.join("UnrealEngine").join(&project),root.join(&project)];
    let project_path=candidates.iter().find(|p| p.is_dir() && fs::symlink_metadata(p).map(|m|!m.is_symlink()).unwrap_or(false) && fs::read_dir(p).map(|mut d|d.next().is_some()).unwrap_or(false));
    let canonical_root=root.canonicalize().ok()?;
    let mut output=vec![];
    if let Some(project_path)=project_path {
        if !project_path.canonicalize().ok()?.starts_with(&canonical_root){return None;}
        let prefix=project_path.strip_prefix(root).ok()?.to_str()?.replace('\\',"/");
        walk_project(project_path,&prefix,"",&excluded,&mut output)?;
    } else if !workspace_scope || !excluded.is_empty() {
        return None;
    }
    if workspace_scope {
        let ue=root.join("UnrealEngine");
        if ue.is_dir() && !fs::symlink_metadata(&ue).ok()?.is_symlink() {
            for e in list(&ue)? {
                let n=e.file_name().into_string().ok()?;
                let k=e.file_type().ok()?;
                if k.is_symlink(){continue;}
                if compare(&n)==compare("Engine") && k.is_dir(){
                    for engine in list(&e.path())?{
                        let name=engine.file_name().into_string().ok()?;
                        let kind=engine.file_type().ok()?;
                        if compare(&name)==compare("Binaries")||kind.is_symlink(){continue;}
                        if kind.is_file()||kind.is_dir(){output.push(literal(&format!("UnrealEngine/{n}/{name}"),kind.is_dir())?);}
                    }
                } else if compare(&n)!=compare(&project) && !compare(&project).starts_with(&format!("{}/",compare(&n))) && (k.is_dir()||k.is_file()) {
                    output.push(literal(&format!("UnrealEngine/{n}"),k.is_dir())?);
                }
            }
        }
    }
    output.sort();output.dedup();Some(output)
}
pub fn resolve_paths(root:&str, project:&str, exclusions:&[String], workspace_scope:bool)->Vec<String>{
    if exclusions.is_empty()&&!workspace_scope {return vec!["//...".into()];}
    resolve_inner(Path::new(root),project,exclusions,workspace_scope).unwrap_or_default()
}
/// Verify a server-reported local path is within this exact workspace and
/// under the immediate parent being enumerated. Never infer a depot mapping
/// from path spelling or from what happens to exist on disk.
pub(crate) fn mapped_child(root: &str, parent: &str, local: &str, directory: bool) -> Option<String> {
    let root = root.replace('\\', "/");
    let root = root.trim_end_matches('/');
    let local = local.replace('\\', "/");
    let local = if directory { local.strip_suffix("/...")? } else { &local };
    let prefix = format!("{root}/{parent}/");
    let comparable = compare(local);
    let expected = compare(&prefix);
    if !comparable.starts_with(&expected) { return None; }
    // Split by path components (not lowercase byte length on Windows).
    let tail = local.split('/').skip(prefix.trim_end_matches('/').split('/').count()).collect::<Vec<_>>().join("/");
    if tail.contains('/') || safe_relative(&tail).is_none() { return None; }
    Some(format!("{parent}/{tail}"))
}

/// Return inclusion state of a mapped subtree or exact file.
pub(crate) fn excluded_or_split(path: &str, exclusions: &[String]) -> (bool, bool) {
    let key = compare(path);
    let excluded = exclusions.iter().any(|e| key == compare(e) || key.starts_with(&format!("{}/", compare(e))));
    let split = exclusions.iter().any(|e| compare(e).starts_with(&format!("{key}/")));
    (excluded, split)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn server_mapped_children_and_nested_exclusion_boundaries() {
        assert_eq!(mapped_child("/scratch/client A", "Game", "/scratch/client A/Game/Map@1/...", true), Some("Game/Map@1".into()));
        assert!(mapped_child("/scratch/client A", "Game", "/scratch/client B/Game/Map/...", true).is_none());
        assert!(mapped_child("/scratch/client A", "Game", "/scratch/client A/Game/Deep/Map/...", true).is_none());
        assert!(mapped_child("/scratch/client A", "Game", "/scratch/client A/Game/../...", true).is_none());
        let ex=vec!["Game/Content/Skip".into()];
        assert_eq!(excluded_or_split("Game/Content", &ex), (false,true));
        assert_eq!(excluded_or_split("Game/Content/Skip/Asset", &ex), (true,false));
        assert_eq!(excluded_or_split("Game/Content/SkipBackup", &ex), (false,false));
    }
    #[test]
    fn exact_files_nested_scopes_and_case() {
        let root=std::env::temp_dir().join(format!("sugs-recovered-paths-{}",std::process::id()));
        let game=root.join("Game");
        fs::create_dir_all(game.join("Content/Deep/Skip")).unwrap();
        fs::create_dir_all(game.join("Content/Deep/Keep")).unwrap();
        fs::create_dir_all(game.join("Config")).unwrap();
        fs::write(game.join("Game.uproject"),"{}").unwrap();
        fs::write(game.join("Hello World@1.cpp"),"data").unwrap();
        let paths=resolve_paths(root.to_str().unwrap(),"Game",&["Content\\Deep\\Skip".into(),"config".into()],false);
        assert!(paths.contains(&"Game/Game.uproject".to_owned()));
        assert!(paths.contains(&"Game/Hello World%401.cpp".to_owned()));
        assert!(paths.contains(&"Game/Content/Deep/Keep/...".to_owned()));
        assert!(!paths.iter().any(|p|p.contains("Skip")));
        assert_eq!(paths.contains(&"Game/Config/...".to_owned()),!cfg!(windows));
        assert!(resolve_paths(root.to_str().unwrap(),"Game",&["../outside".into()],false).is_empty());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn ambiguous_scope_never_widens(){
        assert!(resolve_paths("/unavailable","Game",&["Content".into()],false).is_empty());
        assert!(resolve_paths("/unavailable","Game",&[],true).is_empty());
        assert_eq!(resolve_paths("/unavailable","Game",&[],false),["//..."]);
    }
}
