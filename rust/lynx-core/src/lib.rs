// Copyright 1997-2013, 2014 Thomas E. Dickey
// Copyright (C) 1995 University of Kansas.
//
// This file is part of Lynx, a text-based WWW browser.
// Lynx is free software, distributed under the GNU General Public License,
// version 2. See the repository's COPYING and COPYHEADER files.
// SPDX-License-Identifier: GPL-2.0-only

pub mod config;
pub mod document;
pub mod navigation;

pub use config::{ConfigError, RuntimeConfig};
pub use document::{Document, Form, FormControl, FormControlKind, Link, Script};
pub use navigation::History;
