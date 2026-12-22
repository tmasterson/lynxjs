// Copyright 1997-2013, 2014 Thomas E. Dickey
// Copyright (C) 1995 University of Kansas.
//
// This file is part of Lynx, a text-based WWW browser.
// Lynx is free software, distributed under the GNU General Public License,
// version 2. See the repository's COPYING and COPYHEADER files.
// SPDX-License-Identifier: GPL-2.0-only

use std::fs;
use std::path::{Path, PathBuf};

use lynx_browser::Browser;

fn fixture_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test")
        .join(name)
}

fn assert_golden(fixture: &str, golden: &str) {
    let browser = Browser::new().expect("browser should initialize");
    let page = browser
        .load(
            fixture_path(fixture)
                .to_str()
                .expect("fixture path is UTF-8"),
        )
        .expect("fixture should load");
    let expected = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/golden")
            .join(golden),
    )
    .expect("golden file should load");

    assert_eq!(
        page.document.text,
        expected.replace("\r\n", "\n").trim_end_matches('\n'),
        "rendered output for {fixture} differs from {golden}"
    );
}

#[test]
fn malformed_html_rendering_matches_golden_output() {
    assert_golden("bad-html.html", "bad-html.txt");
}

#[test]
fn script_source_is_not_rendered() {
    assert_golden("page-with-script.html", "page-with-script.txt");
}

#[test]
fn special_url_rendering_matches_golden_output() {
    assert_golden("special_urls.html", "special-urls.txt");
}

#[test]
fn styled_link_rendering_matches_golden_output() {
    assert_golden("test-styles.html", "test-styles.txt");
}
