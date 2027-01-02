//! Project instruction helpers, global files and per-conversation tracking.
mod login_home;
use ai_agent_sdk::{
    context::{ContextSectionScope, ResolveContext},
    instructions::{
        DEFAULT_FILE_NAMES, DEFAULT_INTRO, DEFAULT_MAX_BYTES, DEFAULT_MAX_NESTED_DIRS, DEFAULT_MAX_TRACKED_SCOPES,
        DEFAULT_PROJECT_ROOT_MARKERS, DEFAULT_RETRACTION, DEFAULT_SECTION_ID, InstructionToolTouch,
        LoadedInstructionFile, ProjectInstructions, ancestor_chain, by_depth_then_path, dedupe_by_content,
        default_file_path_from_touch, descendant_dirs_between, find_project_root, render_instructions,
    },
};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
fn defaults() -> Value {
    json!([
        DEFAULT_SECTION_ID,
        DEFAULT_FILE_NAMES,
        DEFAULT_PROJECT_ROOT_MARKERS,
        DEFAULT_INTRO,
        DEFAULT_RETRACTION,
        DEFAULT_MAX_BYTES,
        DEFAULT_MAX_NESTED_DIRS,
        DEFAULT_MAX_TRACKED_SCOPES
    ])
}
fn render() -> Test<Value> {
    let long = "z".repeat(300);
    let mut files = Vec::new();
    for (index, body) in ["alpha", "other", "alpha", &long].into_iter().enumerate() {
        files.push(LoadedInstructionFile {
            content: body.into(),
            absolute_path: format!("/work/{index}"),
            display_path: index.to_string(),
            size: u64::try_from(body.len())?,
            mtime_ms: 100.0 + f64::from(u32::try_from(index)?),
        });
    }
    let deduped = dedupe_by_content(&files);
    let view = render_instructions(&deduped, "Read.", 156).ok_or("no files")?;
    Ok(
        json!({"sources":deduped.iter().map(|f|&f.display_path).collect::<Vec<_>>(),
        "text":view.text,"revision":view.revision,
        "include":view.included.iter().map(|f|&f.display_path).collect::<Vec<_>>(),
        "omit":view.omitted.iter().map(|f|&f.display_path).collect::<Vec<_>>() }),
    )
}

fn input(scope: ContextSectionScope) -> ResolveContext {
    let mut context = ResolveContext::new(scope);
    for failed in [false, true] {
        context.touches.push(InstructionToolTouch {
            tool_name: "lookup".into(),
            raw_arguments: r#"{"file_path":"  src/a/code.ts  "}"#.to_owned(),
            failed,
        });
    }
    context
}

fn paths<P: AsRef<Path>>(root: &Path, list: Vec<P>) -> Test<Vec<String>> {
    list.iter()
        .map(|file| Ok(file.as_ref().strip_prefix(root)?.to_string_lossy().replace('\\', "/")))
        .collect()
}

async fn discover(root: &Path) -> Test<Value> {
    let folder = root.join("src/a");
    fs::create_dir(root.join(".root"))?;
    fs::create_dir_all(&folder)?;
    for (path, body) in [("global", "Global."), ("RULES", "Local."), ("src/RULES", "Source.")] {
        fs::write(root.join(path), body)?;
    }
    let events = Arc::new(Mutex::new(Vec::new()));
    let (touches, limits) = (events.clone(), events.clone());
    let mut project = ProjectInstructions::new(root)
        .intro("Read.")
        .global_file(root.join("global"))
        .file_path_from_touch(move |touch| {
            if let Ok(mut log) = touches.lock() {
                log.extend([json!(touch.tool_name), json!(touch.failed)]);
            }
            Some("src/a/code.ts".into())
        })
        .on_nested_limit(move |limit| {
            if let Ok(mut log) = limits.lock() {
                log.push(json!(limit));
            }
        });
    project.options.id = Some("rules".into());
    project.options.file_names = Some(vec!["RULES".into()]);
    project.options.project_root_markers = Some(vec![".root".into()]);
    project.options.all_files = true;
    project.options.max_nested_dirs = Some(1);
    project.options.max_tracked_scopes = Some(1);
    let resolver = project.resolver()?;
    let scope = ContextSectionScope::new("a", "one");
    let touch = input(scope.clone())
        .touches
        .iter()
        .map(default_file_path_from_touch)
        .collect::<Vec<_>>();
    let section = resolver.clone().section()?;
    let text = section.resolve(input(scope.clone())).await?.ok_or("global")?.text;
    resolver.resolve(input(scope.clone())).await?;
    let loaded = paths(root, resolver.loaded_paths(&scope)?)?;
    resolver
        .resolve(ResolveContext::new(ContextSectionScope::new("a", "two")))
        .await?;
    let mut sorted = ["z", "a/b", "a"];
    sorted.sort_by(|left, right| by_depth_then_path(left, right));
    let events = events.lock().map_err(|_| "events")?.clone();
    Ok(json!({
        "found":find_project_root(&folder,&[".root"]).await?==root,
        "ancestors":paths(root,ancestor_chain(root,&folder)?)?,
        "descendants":paths(root,descendant_dirs_between(root,"src/a/code.ts")?)?,
        "sorted":sorted,"touch":touch,"events":events,"text":text,
        "loaded":loaded,"evicted":resolver.loaded_paths(&scope)?.len(),
    }))
}

#[tokio::test]
async fn files_callbacks_and_rendering_match_the_node_instruction_section() -> Test {
    let home = login_home::Home::create()?;
    let expected: Value = serde_json::from_str(include_str!("instructions_public.json"))?;
    assert_eq!(
        json!({"defaults":defaults(),"render":render()?,"discovery":discover(&home.0).await?}),
        expected
    );
    Ok(())
}
