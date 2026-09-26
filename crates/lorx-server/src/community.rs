//! A repository's community files (HAL-1596): its README, licence, contributing guide, code of
//! conduct and security policy, found where GitHub looks for them (the root, then `.github/`,
//! then `docs/`), and the licence named from its text.

use gix::{ObjectId, Repository};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::code::{self, CodeError, TreeEntry};

/// Licence files larger than this are not read to name them (every licence we know is smaller).
const MAX_LICENSE_BYTES: u64 = 256 * 1024;

/// Where community files may live, in the order they are preferred.
const PLACES: [&str; 3] = ["", ".github", "docs"];

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct CommunityFile {
    /// Its path in the repository, `/`-separated.
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct License {
    pub path: String,
    /// The SPDX identifier (`MIT`, `Apache-2.0`, ...); `null` for a licence we cannot name.
    pub spdx_id: Option<String>,
    /// For display: `MIT License`, `Apache License 2.0`, or `Other` when it is not one we know.
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct Community {
    /// The commit these were read at.
    pub commit: String,
    pub readme: Option<CommunityFile>,
    pub license: Option<License>,
    pub contributing: Option<CommunityFile>,
    pub code_of_conduct: Option<CommunityFile>,
    pub security: Option<CommunityFile>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Readme,
    License,
    Contributing,
    CodeOfConduct,
    Security,
}

/// What a file name says it is: its stem (the name without a documentation extension), matched
/// the way GitHub does, ignoring case.
fn kind_of(name: &str) -> Option<Kind> {
    let lower = name.to_ascii_lowercase();
    let stem = [".md", ".markdown", ".txt", ".rst", ".adoc", ".org", ".html"]
        .iter()
        .find_map(|ext| lower.strip_suffix(ext))
        .unwrap_or(&lower);
    match stem {
        "readme" => Some(Kind::Readme),
        "license" | "licence" | "copying" | "unlicense" | "license-mit" | "license-apache"
        | "mit-license" | "licenses" => Some(Kind::License),
        "contributing" | "contribute" | "contributors-guide" => Some(Kind::Contributing),
        "code_of_conduct" | "code-of-conduct" | "codeofconduct" => Some(Kind::CodeOfConduct),
        "security" => Some(Kind::Security),
        _ => None,
    }
}

/// The best file of `kind` among `entries`: Markdown over plain text, then the shortest name.
fn pick(entries: &[TreeEntry], kind: Kind) -> Option<&TreeEntry> {
    entries
        .iter()
        .filter(|e| e.kind == "file" && kind_of(&e.name) == Some(kind))
        .min_by_key(|e| {
            let n = e.name.to_ascii_lowercase();
            (
                !(n.ends_with(".md") || n.ends_with(".markdown")),
                n.len(),
                n,
            )
        })
}

/// Finds the community files at `commit` and names its licence.
pub fn find(repo: &Repository, commit: ObjectId) -> Result<Community, CodeError> {
    let mut places = Vec::new();
    for dir in PLACES {
        match code::tree(repo, commit, dir) {
            Ok(entries) => places.push(entries),
            Err(CodeError::PathNotFound) => {}
            Err(e) => return Err(e),
        }
    }
    let first = |kind: Kind| -> Option<TreeEntry> {
        places
            .iter()
            .find_map(|entries| pick(entries, kind))
            .cloned()
    };
    let file = |kind: Kind| first(kind).map(|e| CommunityFile { path: e.path });
    // A README only counts at the root or in .github/docs, as for the others; the repository
    // page shows the root one.
    let license = match first(Kind::License) {
        None => None,
        Some(e) => {
            let text = if e.size.unwrap_or(u64::MAX) <= MAX_LICENSE_BYTES {
                code::text_at(repo, commit, &e.path)?
            } else {
                None
            };
            let named = text
                .as_deref()
                .and_then(|t| identify(&String::from_utf8_lossy(t)));
            Some(match named {
                Some((spdx, name)) => License {
                    path: e.path,
                    spdx_id: Some(spdx.to_owned()),
                    name: name.to_owned(),
                },
                None => License {
                    path: e.path,
                    spdx_id: None,
                    name: "Other".to_owned(),
                },
            })
        }
    };
    Ok(Community {
        commit: commit.to_string(),
        readme: file(Kind::Readme),
        license,
        contributing: file(Kind::Contributing),
        code_of_conduct: file(Kind::CodeOfConduct),
        security: file(Kind::Security),
    })
}

/// Lower case, letters and digits only, single spaces: licence texts differ in wrapping,
/// punctuation, quotes and markup, never in these words.
fn normalise(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = true;
    for c in text.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
            space = false;
        } else if !space {
            out.push(' ');
            space = true;
        }
    }
    out.trim_end().to_owned()
}

/// How much of a licence's opening its title and version are looked for in: past a copyright
/// line or a project name, never as far as the body, where licences name each other (GPL-3.0's
/// section 13 names the Affero GPL; MPL-2.0 lists the GPLs as secondary licences).
const TITLE_WINDOW: usize = 400;

/// Names a licence from its text: its SPDX identifier and display name. Licences with a title
/// (the GPL family, Apache, MPL, EPL, Boost, CC0) are named by the title and version at the
/// top only; the permissive ones without one (MIT, ISC, the BSDs, the Unlicense) by the
/// sentences that make them what they are. Anything else, including a title whose version
/// cannot be told, is not named: better "Other" than a wrong licence.
pub fn identify(text: &str) -> Option<(&'static str, &'static str)> {
    let t = normalise(text);
    let head: &str = match t.char_indices().nth(TITLE_WINDOW) {
        Some((i, _)) => &t[..i],
        None => &t,
    };
    let top = |p: &str| head.contains(p);
    let has = |p: &str| t.contains(p);

    // The GPL family, most specific title first; each needs its version stated.
    if top("gnu affero general public license") {
        return top("version 3").then_some(("AGPL-3.0", "GNU Affero General Public License v3.0"));
    }
    if top("gnu lesser general public license") {
        if top("version 2 1") {
            return Some(("LGPL-2.1", "GNU Lesser General Public License v2.1"));
        }
        return top("version 3").then_some(("LGPL-3.0", "GNU Lesser General Public License v3.0"));
    }
    if top("gnu library general public license") {
        return top("version 2").then_some(("LGPL-2.0", "GNU Library General Public License v2.0"));
    }
    if top("gnu general public license") {
        if top("version 3") {
            return Some(("GPL-3.0", "GNU General Public License v3.0"));
        }
        if top("version 2") {
            return Some(("GPL-2.0", "GNU General Public License v2.0"));
        }
        return None;
    }
    if top("apache license") && top("version 2 0") {
        return Some(("Apache-2.0", "Apache License 2.0"));
    }
    if top("mozilla public license version 2 0") || top("mozilla public license v 2 0") {
        return Some(("MPL-2.0", "Mozilla Public License 2.0"));
    }
    if top("eclipse public license v 2 0") || top("eclipse public license version 2 0") {
        return Some(("EPL-2.0", "Eclipse Public License 2.0"));
    }
    if top("boost software license version 1 0") {
        return Some(("BSL-1.0", "Boost Software License 1.0"));
    }
    if top("cc0 1 0 universal") {
        return Some(("CC0-1.0", "Creative Commons Zero v1.0 Universal"));
    }
    if has("this is free and unencumbered software released into the public domain") {
        return Some(("Unlicense", "The Unlicense"));
    }
    if has(
        "permission to use copy modify and or distribute this software for any purpose with or without fee is hereby granted",
    ) || has(
        "permission to use copy modify and distribute this software for any purpose with or without fee is hereby granted",
    ) {
        return Some(("ISC", "ISC License"));
    }
    if has(
        "redistribution and use in source and binary forms with or without modification are permitted",
    ) {
        if has("neither the name") || has("the names of its contributors may not be used") {
            return Some((
                "BSD-3-Clause",
                "BSD 3-Clause \"New\" or \"Revised\" License",
            ));
        }
        return Some(("BSD-2-Clause", "BSD 2-Clause \"Simplified\" License"));
    }
    if has("permission is hereby granted free of charge to any person obtaining a copy")
        && has("the above copyright notice and this permission notice shall be included")
    {
        return Some(("MIT", "MIT License"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIT: &str = "MIT License\n\nCopyright (c) 2026 Anna\n\nPermission is hereby granted, free of charge, to any person obtaining a copy\nof this software and associated documentation files (the \"Software\"), to deal\nin the Software without restriction...\n\nThe above copyright notice and this permission notice shall be included in all\ncopies or substantial portions of the Software.\n";
    const APACHE: &str = "                                 Apache License\n                           Version 2.0, January 2004\n                        http://www.apache.org/licenses/\n";
    const GPL3: &str = "                    GNU GENERAL PUBLIC LICENSE\n                       Version 3, 29 June 2007\n";
    const GPL2: &str = "                    GNU GENERAL PUBLIC LICENSE\n                       Version 2, June 1991\n";
    const AGPL: &str = "                    GNU AFFERO GENERAL PUBLIC LICENSE\n                       Version 3, 19 November 2007\n ... GNU General Public License ...";
    const LGPL21: &str = "GNU LESSER GENERAL PUBLIC LICENSE\nVersion 2.1, February 1999\n ... GNU General Public License";
    const BSD3: &str = "Redistribution and use in source and binary forms, with or without\nmodification, are permitted provided that the following conditions are met:\n...\n3. Neither the name of the copyright holder nor the names of its\n   contributors may be used ...";
    const BSD2: &str = "Redistribution and use in source and binary forms, with or without\nmodification, are permitted provided that the following conditions are met:\n1. ...\n2. ...";
    const ISC: &str = "ISC License\n\nPermission to use, copy, modify, and/or distribute this software for any\npurpose with or without fee is hereby granted, provided that the above\ncopyright notice and this permission notice appear in all copies.";
    const UNLICENSE: &str =
        "This is free and unencumbered software released into the public domain.";
    const MPL: &str = "Mozilla Public License Version 2.0\n==================================";

    #[test]
    fn licences_are_named_from_their_text() {
        for (text, spdx) in [
            (MIT, "MIT"),
            (APACHE, "Apache-2.0"),
            (GPL3, "GPL-3.0"),
            (GPL2, "GPL-2.0"),
            (AGPL, "AGPL-3.0"),
            (LGPL21, "LGPL-2.1"),
            (BSD3, "BSD-3-Clause"),
            (BSD2, "BSD-2-Clause"),
            (ISC, "ISC"),
            (UNLICENSE, "Unlicense"),
            (MPL, "MPL-2.0"),
        ] {
            assert_eq!(identify(text).map(|(s, _)| s), Some(spdx), "{text}");
        }
        assert_eq!(identify("All rights reserved. Do not copy."), None);
    }

    /// Every licence we name, as its whole canonical text (the SPDX list's), is named right.
    #[test]
    fn the_whole_canonical_texts_are_named_right() {
        macro_rules! fixture {
            ($f:literal) => {
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/fixtures/licenses/",
                    $f
                ))
            };
        }
        for (text, spdx) in [
            (fixture!("MIT.txt"), "MIT"),
            (fixture!("ISC.txt"), "ISC"),
            (fixture!("BSD-2-Clause.txt"), "BSD-2-Clause"),
            (fixture!("BSD-3-Clause.txt"), "BSD-3-Clause"),
            (fixture!("Apache-2.0.txt"), "Apache-2.0"),
            (fixture!("GPL-2.0-only.txt"), "GPL-2.0"),
            (fixture!("GPL-3.0-only.txt"), "GPL-3.0"),
            (fixture!("LGPL-2.1-only.txt"), "LGPL-2.1"),
            (fixture!("LGPL-3.0-only.txt"), "LGPL-3.0"),
            (fixture!("AGPL-3.0-only.txt"), "AGPL-3.0"),
            (fixture!("MPL-2.0.txt"), "MPL-2.0"),
            (fixture!("EPL-2.0.txt"), "EPL-2.0"),
            (fixture!("BSL-1.0.txt"), "BSL-1.0"),
            (fixture!("CC0-1.0.txt"), "CC0-1.0"),
            (fixture!("Unlicense.txt"), "Unlicense"),
        ] {
            assert_eq!(identify(text).map(|(s, _)| s), Some(spdx), "{spdx}");
        }
    }

    /// Whole licences name each other in their bodies; only the title counts.
    #[test]
    fn a_licence_naming_another_in_its_body_is_still_itself() {
        let body = "Lorem ipsum dolor sit amet. ".repeat(40);
        let gpl3 = format!("{GPL3}\n{body}\n13. Use with the GNU Affero General Public License.\n");
        let gpl2 = format!(
            "{GPL2}\n{body}\nIf this is what you want to do, use the GNU Library General Public License instead of this License.\n"
        );
        let gpl2_updated = format!(
            "{GPL2}\n{body}\nuse the GNU Lesser General Public License instead of this License.\n"
        );
        let mpl = format!(
            "{MPL}\n{body}\n1.12. \"Secondary License\" means either the GNU General Public License, Version 2.0, the GNU Lesser General Public License, Version 2.1, the GNU Affero General Public License, Version 3.0, or any later versions of those licenses.\n"
        );
        let epl = format!(
            "Eclipse Public License - v 2.0\n\n{body}\n\"Secondary License\" means either the GNU General Public License, Version 2.0, or any later versions.\n"
        );
        for (text, spdx) in [
            (gpl3.as_str(), "GPL-3.0"),
            (gpl2.as_str(), "GPL-2.0"),
            (gpl2_updated.as_str(), "GPL-2.0"),
            (mpl.as_str(), "MPL-2.0"),
            (epl.as_str(), "EPL-2.0"),
        ] {
            assert_eq!(identify(text).map(|(s, _)| s), Some(spdx), "{spdx}");
        }
    }

    #[test]
    fn a_licence_whose_version_cannot_be_told_is_not_guessed() {
        assert_eq!(
            identify("This program is licensed under the GNU General Public License."),
            None
        );
        assert_eq!(
            identify("Licensed under the GNU Affero General Public License."),
            None
        );
    }

    #[test]
    fn wrapping_and_markup_do_not_matter() {
        let wrapped = "# MIT License\n\n**Permission is hereby granted, free of\ncharge**, to any person obtaining a copy... *The above copyright notice\nand this permission notice shall be included* in all copies.";
        assert_eq!(identify(wrapped).map(|(s, _)| s), Some("MIT"));
    }

    #[test]
    fn file_names_are_read_as_github_reads_them() {
        for (name, kind) in [
            ("LICENSE", Some(Kind::License)),
            ("LICENCE.md", Some(Kind::License)),
            ("COPYING", Some(Kind::License)),
            ("license.txt", Some(Kind::License)),
            ("CONTRIBUTING.md", Some(Kind::Contributing)),
            ("CODE_OF_CONDUCT.md", Some(Kind::CodeOfConduct)),
            ("code-of-conduct.rst", Some(Kind::CodeOfConduct)),
            ("SECURITY.md", Some(Kind::Security)),
            ("README.md", Some(Kind::Readme)),
            ("LICENSE.rs", None),
            ("licensing.md", None),
        ] {
            assert!(kind_of(name) == kind, "{name}");
        }
    }
}
