//! Scale & performance integration tests verifying Notepad-- RS handles large
//! documents and multi-megabyte mmap files quickly with low memory overhead.

use ndd_bigfile::{recommend_open_mode, BigFileReader, OpenMode};
use ndd_core::{Document, Position, SortMode};
use std::io::Write;
use std::time::Instant;
use tempfile::NamedTempFile;

#[test]
fn large_rope_100k_lines_edit_undo_and_sort_fast() {
    let mut raw = String::with_capacity(2_500_000);
    for i in 0..100_000 {
        raw.push_str(&format!("line_{i:06}: payload_value_{}\n", 100_000 - i));
    }
    let t0 = Instant::now();
    let mut doc = Document::from_text("big.log", &raw, "txt");
    let load_ms = t0.elapsed().as_millis();
    assert!(doc.line_count() >= 100_000);

    let t1 = Instant::now();
    doc.set_cursor(Position::new(50_000, 5), false);
    assert!(doc.insert_text("INSERTED_"));
    let edit_us = t1.elapsed().as_micros();
    assert!(doc.line_text(50_000).contains("INSERTED_"));
    assert!(doc.undo());
    assert!(!doc.line_text(50_000).contains("INSERTED_"));

    let t2 = Instant::now();
    assert!(doc.sort_lines(SortMode::LexDesc));
    let sort_ms = t2.elapsed().as_millis();

    eprintln!(
        "[PERF] 100k lines: load={load_ms}ms, mid-file Rope insert={edit_us}us, full sort={sort_ms}ms"
    );
    assert!(edit_us < 50_000, "mid-file rope edit should be instant");
}

#[test]
fn mmap_bigfile_32mb_index_goto_and_search_fast() {
    let mut tmp = NamedTempFile::new().unwrap();
    let mut chunk = String::with_capacity(64 * 1024);
    for i in 0..1024 {
        chunk.push_str(&format!(
            "2026-12-25 10:30:00 [INFO] worker-{:02} processed event batch ok payload=0123456789abcdef\n",
            i % 16
        ));
    }
    let chunk_bytes = chunk.as_bytes();
    // Write ~32 MB (~360k lines)
    for b in 0..360 {
        tmp.write_all(chunk_bytes).unwrap();
        if b == 300 {
            tmp.write_all(b"2026-12-25 10:31:59 [CRITICAL] NEEDLE_IN_HAYSTACK_9999\n")
                .unwrap();
        }
    }
    tmp.flush().unwrap();

    let rec = recommend_open_mode(tmp.path(), 20).unwrap();
    assert_eq!(rec.recommended, OpenMode::BigTextIndexed);

    let t0 = Instant::now();
    let mut reader = BigFileReader::open_indexed(tmp.path(), None).unwrap();
    let index_ms = t0.elapsed().as_millis();
    assert!(reader.block_count() >= 30);

    let t1 = Instant::now();
    let (_, local) = reader.goto_line(200_000).unwrap();
    let lines = reader.read_current_lines().unwrap();
    let goto_ms = t1.elapsed().as_millis();
    assert_eq!(lines[local].0, 200_000);

    let t2 = Instant::now();
    let hits = reader
        .search("NEEDLE_IN_HAYSTACK_9999", true, false, 10)
        .unwrap();
    let search_ms = t2.elapsed().as_millis();
    assert_eq!(hits.len(), 1);

    eprintln!(
        "[PERF] 32MB mmap bigfile ({} blocks, {:?} lines): index={index_ms}ms, goto_line={goto_ms}ms, full_search={search_ms}ms",
        reader.block_count(),
        reader.total_lines()
    );
}
