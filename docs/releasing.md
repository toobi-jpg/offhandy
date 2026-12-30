# Make a release

A release is a zip with the program and the plugin. The file `.claude-plugin/marketplace.json` on the main branch names this zip and its SHA-256. Claude Code installs exactly that file.

## Every release

1. Set the new version in `Cargo.toml` and `.claude-plugin/plugin.json`, run `cargo build`, which changes `Cargo.lock`, and describe the changes in `CHANGELOG.md`. Run `python tests/all.py` on a normal PC: on GitHub, the tests of websites and apps are only a warning. Merge that.
2. Make the tag on the main branch:

   ```powershell
   git tag v0.2.0; git push origin v0.2.0
   ```

   The workflow [release](../.github/workflows/release.yml) builds and tests the zip, signs a record of the build and makes a **draft** of the release.
3. Download the zip of the draft and check its record as [SECURITY.md](../SECURITY.md#the-program-itself) shows. Unpack it, run `powershell -ExecutionPolicy Bypass -File offhandy\scripts\install.ps1` and do one job on a website and one in an app.
4. Publish the draft. From then on, nobody can change its files or its tag.
5. Put the `marketplace.json` of the release into the repository and merge that. From then on, new installations and updates get this version:

   ```powershell
   gh release download v0.2.0 --pattern marketplace.json --dir .claude-plugin --clobber
   ```

To build the same files on your own PC, run `powershell -ExecutionPolicy Bypass -File scripts\package.ps1`. They are in `target\package`.

To take a draft back, run `gh release delete v0.2.0 --cleanup-tag`.

## The first release

Until step 6, nobody can install the plugin: `marketplace.json` has only zeros as its SHA-256. So keep to this order:

1. Make the repository public. A private one gets no signed record of the build, and on a free plan it has no rules for branches and tags.
2. Switch on the settings [below](#once-for-a-new-repository). The approval of each release and the rule for the tags have to be there before the first tag.
3. Make the tag, as in [Every release](#every-release).
4. Check the draft: its record, the installation, one job on a website and one in an app.
5. Publish it.
6. Commit the `marketplace.json` of the release and merge that.
7. Test the installation as a stranger: on a PC or a Windows account that never had Offhandy, only with what [INSTALL.md](../INSTALL.md) says.
8. Now announce it.

When the repository is public, add the badges for the release and the stars to the README.

## Once, for a new repository

These commands turn on private reports of security problems, warnings about dependencies and releases that nobody can change. They let a workflow use only actions with a fixed SHA, and give its token read rights:

```powershell
$repo = 'repos/toobi-jpg/offhandy'
gh api -X PUT $repo/private-vulnerability-reporting
gh api -X PUT $repo/vulnerability-alerts
gh api -X PUT $repo/immutable-releases
gh api -X PUT $repo/actions/permissions/workflow -f default_workflow_permissions=read -F can_approve_pull_request_reviews=false
gh api -X PUT $repo/actions/permissions -F enabled=true -f allowed_actions=all -F sha_pinning_required=true
```

GitHub's own search looks only at the name, the description and the topics, not at the README. The description is also the title of the page in other search engines:

```powershell
gh repo edit toobi-jpg/offhandy --description "Faster, cheaper computer use for AI agents on Windows. Claude Code, Codex, Antigravity and other MCP clients click, type and fill in forms on websites and in desktop apps, in the background, while you keep working. On websites it needs 45% less time, 51% less money and 71% fewer tokens than the next best tool. Free and open source." --add-topic "computer-use,computer-use-agent,ai-agents,mcp,mcp-server,claude-code,claude-code-plugin,agent-skills,codex,antigravity,browser-automation,desktop-automation,windows-automation,ui-automation,windows,rust"
```

The rest is in the settings of the repository:

- **General > Social preview:** upload [social.png](../assets/social.png). It is the picture under a shared link.

These need a public repository on a free plan:

- **Rules > Rulesets:** changes of the main branch only by pull request, and only when the check `All checks` has passed. Only you make tags `v*`.
- **Environments > release:** you approve each release.
- **Advanced Security:** secret scanning with push protection, and the default setup of CodeQL.
