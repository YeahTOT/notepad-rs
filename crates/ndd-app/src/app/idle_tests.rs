//! Exercise the real update loop without system plugins, preferences, or a native window.
use super::*;
use crate::tabs::BigFileTabState;
use egui::{pos2, Event, Modifiers, MouseWheelUnit, RawInput, Rect, ViewportCommand, ViewportId};
use ndd_bigfile::{BigFileReader, OpenMode};
use tempfile::NamedTempFile;

fn clean_app(ctx: &Context) -> NotepadApp {
    use clap::Parser;
    let cli = CliArgs::parse_from(["notepad-rs", "--clean", "--lang", "en"]);
    NotepadApp::with_plugins(ctx, cli, PluginManager::default())
}

fn run_frame(app: &mut NotepadApp, ctx: &Context, input: RawInput) -> egui::FullOutput {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1300.0, 800.0))),
        ..input
    };
    let mut frame = eframe::Frame::_new_kittest();
    ctx.run(raw, |ctx| eframe::App::update(app, ctx, &mut frame))
}

fn settled_delay(app: &mut NotepadApp, ctx: &Context, focused: bool) -> Duration {
    // Let scroll bar animations and egui's initial extra repaints finish.
    let frame = || RawInput {
        focused,
        ..Default::default()
    };
    for _ in 0..16 {
        run_frame(app, ctx, frame());
    }
    run_frame(app, ctx, frame()).viewport_output[&ViewportId::ROOT].repaint_delay
}

fn immediate_repaints(ctx: &Context) -> std::sync::mpsc::Receiver<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    ctx.set_request_repaint_callback(move |info| {
        if info.delay.is_zero() {
            let _ = tx.send(());
        }
    });
    rx
}

fn text_center(output: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
    output.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect().center()),
        _ => None,
    })
}

fn click(app: &mut NotepadApp, ctx: &Context, pos: egui::Pos2) {
    for pressed in [true, false] {
        run_frame(
            app,
            ctx,
            RawInput {
                events: vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
    }
}

fn wait_for_text(app: &mut NotepadApp, ctx: &Context, label: &str) -> egui::FullOutput {
    let rx = immediate_repaints(ctx);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let out = run_frame(app, ctx, RawInput::default());
        if text_center(&out, label).is_some() {
            return out;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "timed out waiting for {label}");
        if !out.viewport_output[&ViewportId::ROOT]
            .repaint_delay
            .is_zero()
        {
            rx.recv_timeout(remaining)
                .unwrap_or_else(|_| panic!("no wakeup for {label}"));
        }
    }
}

#[test]
fn idle_big_file_stops_repainting_and_handles_input_after_an_overnight_gap() {
    let file = NamedTempFile::new().unwrap();
    std::fs::write(
        file.path(),
        format!("first record\n{}", "a log record\n".repeat(100_000)),
    )
    .unwrap();
    let reader = BigFileReader::open_indexed(file.path(), None).unwrap();
    let ctx = Context::default();
    let mut app = clean_app(&ctx);
    app.tabs[0] = TabContent::BigFile(Box::new(BigFileTabState::new(reader)));

    let initial = run_frame(&mut app, &ctx, RawInput::default());
    assert!(initial.viewport_output[&ViewportId::ROOT]
        .commands
        .iter()
        .any(|cmd| matches!(cmd, ViewportCommand::Title(_))));
    wait_for_text(&mut app, &ctx, "first record");
    let mut titles = 0;
    let mut immediate = 0;
    for i in 0..40 {
        let out = run_frame(&mut app, &ctx, RawInput::default());
        let vp = &out.viewport_output[&ViewportId::ROOT];
        titles += vp
            .commands
            .iter()
            .filter(|cmd| matches!(cmd, ViewportCommand::Title(_)))
            .count();
        if i >= 10 && vp.repaint_delay.is_zero() {
            immediate += 1;
        }
    }
    assert_eq!(
        immediate, 0,
        "idle frames are still redrawing, {titles} title commands"
    );
    assert_eq!(titles, 0);

    // Model an overnight focus gap. Hit-test against the actual drawn controls.
    let time = ctx.input(|i| i.time) + 1.0;
    let before = run_frame(
        &mut app,
        &ctx,
        RawInput {
            time: Some(time),
            focused: false,
            events: vec![Event::WindowFocused(false), Event::PointerGone],
            ..Default::default()
        },
    );
    let row = text_center(&before, "first record").unwrap();
    run_frame(
        &mut app,
        &ctx,
        RawInput {
            time: Some(time + 12.0 * 3600.0),
            events: vec![
                Event::WindowFocused(true),
                Event::PointerMoved(row),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Line,
                    delta: vec2(0.0, -6.0),
                    modifiers: Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    for _ in 0..10 {
        run_frame(&mut app, &ctx, RawInput::default());
    }
    let after = run_frame(&mut app, &ctx, RawInput::default());
    assert!(text_center(&after, "first record").is_none());
    assert!(text_center(&after, "a log record").is_some());
    click(&mut app, &ctx, text_center(&after, "Case").unwrap());
    assert!(matches!(&app.tabs[0], TabContent::BigFile(bf) if bf.search_case));
}

#[test]
fn streaming_page_does_not_clear_cached_rows_when_disk_is_unavailable() {
    let ctx = Context::default();
    let mut app = clean_app(&ctx);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("log.txt");
    let row = "page one line 1\n";
    let first = row.repeat(ndd_bigfile::reader::SUPER_BIG_PAGE_BYTES / row.len());
    let contents = format!("{first}page two\n");
    std::fs::write(&path, &contents).unwrap();
    app.open_path_in_mode(path.clone(), OpenMode::SuperBigStreaming, true);
    wait_for_text(&mut app, &ctx, "page one line 1");
    std::fs::remove_file(&path).unwrap();
    app.action_paged_next();
    let failed = wait_for_text(&mut app, &ctx, "Retry");
    assert!(text_center(&failed, "page one line 1").is_some());
    assert!(text_center(&failed, "Showing cached block 1").is_some());

    std::fs::write(&path, &contents).unwrap();
    click(&mut app, &ctx, text_center(&failed, "Retry").unwrap());
    let recovered = wait_for_text(&mut app, &ctx, "page two");
    assert!(text_center(&recovered, "page one line 1").is_none());
    assert!(text_center(&recovered, "Retry").is_none());
}

#[test]
fn newer_navigation_supersedes_a_pending_page() {
    let ctx = Context::default();
    let mut app = clean_app(&ctx);
    let file = NamedTempFile::new().unwrap();
    std::fs::write(file.path(), "old page\nlatest page\n").unwrap();
    let reader = BigFileReader::open_super_big(file.path(), None).unwrap();
    let mut state = BigFileTabState::new(reader);
    // Change offset within the same block before consuming the first result.
    assert!(state.poll_page(&ctx));
    state.reader.goto_offset("old page\n".len() as u64);
    state.refresh_page();
    app.tabs[0] = TabContent::BigFile(Box::new(state));
    let out = wait_for_text(&mut app, &ctx, "latest page");
    assert!(text_center(&out, "old page").is_none());
}

#[test]
fn background_file_checks_wake_the_view_and_follow_tab_reorders() {
    let ctx = Context::default();
    let mut app = clean_app(&ctx);
    let file = NamedTempFile::new().unwrap();
    app.open_path_in_mode(file.path().to_owned(), OpenMode::Normal, false);
    app.new_untitled_tab();
    let delay = settled_delay(&mut app, &ctx, false);
    assert!(!delay.is_zero() && delay <= Duration::from_millis(1500));

    let rx = immediate_repaints(&ctx);
    std::fs::write(file.path(), "external edit").unwrap();
    app.last_external_poll = Instant::now() - Duration::from_secs(2);
    app.poll_background_timers(&ctx);
    rx.recv_timeout(Duration::from_secs(2))
        .expect("file change did not wake the window");
    app.reorder_tab(0, 1);
    run_frame(&mut app, &ctx, RawInput::default());
    assert_eq!(
        app.tabs[1].as_text().unwrap().external_change,
        ExternalFileChange::ModifiedOnDisk
    );
    assert_eq!(
        app.tabs[0].as_text().unwrap().external_change,
        ExternalFileChange::None
    );
}

#[test]
fn saved_document_ignores_a_pending_external_change_result() {
    let ctx = Context::default();
    let mut app = clean_app(&ctx);
    let file = NamedTempFile::new().unwrap();
    app.open_path_in_mode(file.path().to_owned(), OpenMode::Normal, false);
    settled_delay(&mut app, &ctx, false);
    let rx = immediate_repaints(&ctx);
    std::fs::write(file.path(), "changed").unwrap();
    app.last_external_poll = Instant::now() - Duration::from_secs(2);
    app.poll_background_timers(&ctx);
    rx.recv_timeout(Duration::from_secs(2)).unwrap();
    // The user saved between the background check and the next frame.
    let tx = app.active_text_mut().unwrap();
    tx.doc.insert_text("new local version");
    tx.doc.save_to(file.path()).unwrap();
    run_frame(&mut app, &ctx, RawInput::default());
    assert_eq!(
        app.active_text().unwrap().external_change,
        ExternalFileChange::None
    );
}

#[test]
fn autosave_and_toast_expiry_work_without_user_input() {
    let ctx = Context::default();
    let mut app = clean_app(&ctx);
    let file = NamedTempFile::new().unwrap();
    app.open_path_in_mode(file.path().to_owned(), OpenMode::Normal, false);
    app.config.watch_external_changes = false;
    app.config.auto_save_enabled = true;
    app.config.auto_save_interval_secs = 10;
    app.active_text_mut()
        .unwrap()
        .doc
        .insert_text("saved in background");
    let delay = settled_delay(&mut app, &ctx, false);
    assert!(!delay.is_zero() && delay <= Duration::from_secs(10));
    app.last_auto_save = Instant::now() - Duration::from_secs(11);
    let out = run_frame(&mut app, &ctx, RawInput::default());
    assert_eq!(
        std::fs::read_to_string(file.path()).unwrap(),
        "saved in background"
    );
    assert!(out.viewport_output[&ViewportId::ROOT]
        .commands
        .iter()
        .any(|cmd| matches!(cmd, ViewportCommand::Title(t) if !t.starts_with('*'))));
    assert!(!app.status_toast.is_empty());
    let delay = settled_delay(&mut app, &ctx, false);
    assert!(!delay.is_zero() && delay <= Duration::from_secs(5));
    app.status_toast_until = Some(Instant::now());
    run_frame(&mut app, &ctx, RawInput::default());
    assert!(app.status_toast.is_empty());
}

#[test]
fn idle_app_wakes_on_single_instance_message() {
    let dir = tempfile::tempdir().unwrap();
    let endpoint = dir.path().join("ipc");
    let ctx = Context::default();
    let mut app = clean_app(&ctx);
    app.single_instance = Some(NotepadApp::listen_for_files(&ctx, endpoint.clone()).unwrap());
    assert_eq!(settled_delay(&mut app, &ctx, false), Duration::MAX);
    let rx = immediate_repaints(&ctx);
    assert!(ndd_config::single_instance::try_send_to_existing_at(
        &endpoint,
        &[]
    ));
    rx.recv_timeout(Duration::from_secs(2))
        .expect("IPC did not wake the window");
    let out = run_frame(&mut app, &ctx, RawInput::default());
    assert!(out.viewport_output[&ViewportId::ROOT]
        .commands
        .iter()
        .any(|cmd| matches!(cmd, ViewportCommand::Focus)));
}

#[test]
fn unfocused_text_view_suspends_blink_until_focus_returns() {
    let ctx = Context::default();
    let mut app = clean_app(&ctx);
    let doc = Document::from_text("log.txt", &"a record\n".repeat(32_000), "txt");
    app.tabs[0] = TabContent::Text(Box::new(TextTabState::new(doc, false)));
    assert_eq!(settled_delay(&mut app, &ctx, false), Duration::MAX);
    let delay = settled_delay(&mut app, &ctx, true);
    assert!(!delay.is_zero() && delay <= Duration::from_millis(500));
}
