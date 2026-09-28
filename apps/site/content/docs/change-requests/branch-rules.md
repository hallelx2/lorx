---
title: Branch rules
description: Protect branches so they change only through change requests, and can't be force-pushed or deleted.
---

A repository's admins set branch rules under the repository's **Settings → Branch rules**. A rule names a branch, or a pattern like `release/*`, and can:

- **require a change request**: the branch changes only by merging one, never by a direct push;
- **block force pushes**: history on the branch can't be rewritten;
- **block deletion**: the branch can't be deleted.

A push that breaks a rule is refused, with the rule named in git's output. Anyone who can read the repository can see its rules.
