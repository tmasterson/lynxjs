// Copyright 1997-2013, 2014 Thomas E. Dickey
// Copyright (C) 1995 University of Kansas.
//
// This file is part of Lynx, a text-based WWW browser.
// Lynx is free software, distributed under the GNU General Public License,
// version 2. See the repository's COPYING and COPYHEADER files.
// SPDX-License-Identifier: GPL-2.0-only

use std::path::Path;

use lynx_browser::Browser;
use lynx_core::FormControlKind;

#[test]
fn tags_fixture_exposes_links_and_typed_form_controls() {
    let browser = Browser::new().expect("browser should initialize");
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/tags.html");
    let page = browser
        .load(path.to_str().expect("fixture path is UTF-8"))
        .expect("fixture should load");

    assert_eq!(page.document.links.len(), 1);
    assert_eq!(page.document.links[0].href, "#imagemap");
    assert_eq!(page.document.forms.len(), 3);

    let first_form = &page.document.forms[0];
    assert_eq!(first_form.method, "GET");
    assert_eq!(first_form.controls.len(), 5);
    assert!(matches!(first_form.controls[0].kind, FormControlKind::Text));
    assert_eq!(first_form.controls[0].name, "First");
    assert!(matches!(
        first_form.controls[2].kind,
        FormControlKind::TextArea
    ));

    let second_form = &page.document.forms[1];
    assert_eq!(second_form.controls.len(), 5);
    assert!(matches!(
        second_form.controls[0].kind,
        FormControlKind::Checkbox { checked: false }
    ));

    let third_form = &page.document.forms[2];
    assert!(matches!(
        &third_form.controls[0].kind,
        FormControlKind::Select { options }
            if options == &[
                "first option".to_owned(),
                "second option".to_owned(),
                "third option".to_owned()
            ]
    ));
}
