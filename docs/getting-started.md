# Getting started with Brago

Start with a sample journal, then make a real entry and turn it into a review. You only need the downloaded executable and a browser. Codex is optional.

[Download](#1-download-brago) · [Try the demo](#2-explore-the-sample-journal) · [Start your journal](#3-create-your-own-journal) · [Export a review](#6-draft-and-export-a-review) · [Optional automation](#optional-automation)

## 1. Download Brago

If you have Cargo, run `cargo install brago`, then `brago demo`. Skip the ZIP instructions and use `brago` wherever this guide shows `./brago` or `.\brago.exe`.

To install a prebuilt executable, open the [latest GitHub Release](https://github.com/LiXuanqi/brago/releases/latest). Sign in with a GitHub account that has repository access if prompted. Under **Assets**, choose one ZIP.

| Computer | File |
| --- | --- |
| Mac with Apple silicon (M series) | `brago-macos-arm64.zip` |
| Mac with an Intel processor | `brago-macos-x64.zip` |
| Windows on x64 | `brago-windows-x64.zip` |
| Linux on x64 with glibc | `brago-linux-x64.zip` |

On a Mac, **Apple menu → About This Mac** shows the chip or processor. On Linux, `uname -m` prints `x86_64` on supported processors. The GitHub **Source code** archives are for building Brago yourself.

Extract the ZIP into a folder you intend to keep. Open Terminal or PowerShell in the folder containing `brago` or `brago.exe`. Keep this executable separate from your journal so you can replace it when updating. These builds are unsigned. If your computer blocks the executable, follow your organization's software policy or [build from source](reference.md#build-from-source).

## 2. Explore the sample journal

Run the commands for your system. On macOS and Linux you only need to set the executable permission once per download.

**macOS or Linux**

```sh
chmod +x ./brago
./brago demo
```

**Windows PowerShell**

```powershell
.\brago.exe demo
```

Look for **Sample journal** in the browser. If no tab opens, copy the full URL printed in the terminal. The demo chooses a free port each time. Keep the terminal open.

1. In **Timeline**, open **Prevented duplicate checkout charges**. Compare the journal description with Maya's contribution and the replay results under **Evidence**.
2. Open **People → Maya Chen**. You should see four shared activities across projects. One is still awaiting review.
3. Open **Reports → Peer review — Maya Chen**. The saved draft has three citations. Click a number in **Sources**, then **Preview export** to see what would be shared.
4. Open **Backfill** and select the ready session. Three accounts match automatically. Try **Use for this scan** for Priya's suggested GitHub account. Open **Clarified pending transfer states**, check her contribution and select **Approve note**. **Review import** shows how many notes you approved. All data in this session is fictional.

![Maya Chen’s linked accounts, shared activities and contribution notes](images/people.jpg)

The demo uses recent dates, so yours may differ from the screenshots. It has no access to your registered journals. Press **Ctrl+C** in the terminal to stop it and discard changes. A file you downloaded separately stays on your computer.

## 3. Create your own journal

A workspace is a folder of Markdown files. The next command creates a folder called `Brago` in your home directory and gives it the local nickname `work`. Choose another private folder if your home directory is shared or synced. Run **init** just once.

**macOS or Linux**

```sh
./brago init "$HOME/Brago" --name work
./brago -w work serve
```

**Windows PowerShell**

```powershell
.\brago.exe init "$HOME\Brago" --name work
.\brago.exe -w work serve
```

Open [http://127.0.0.1:4820](http://127.0.0.1:4820). Check that **work** appears in the workspace selector and the sample banner is gone. The server gives access to registered journals on this computer. Keep it on a trusted machine and don't forward its port.

**Next time**, run only the `serve` command. Closing the browser leaves the server running. Ctrl+C stops it and leaves your real journal on disk.

## 4. Record a contribution and its evidence

Use a real example from your week. The following fictional entry illustrates the level of detail that will help later.

1. Choose **New entry** and enter a title such as *Prevented duplicate checkout charges*.
2. Describe your action and how you checked the result. For example, *I fixed a race between checkout and the retry worker. We replayed 12,400 staging events without a duplicate charge.* Use numbers only if you can verify them.
3. Set the work date, enter `payments` under **Projects** and `reliability` under **Tags**. A new project name can be used immediately.
4. Choose **Save entry**. Entries you write yourself are confirmed. Find the new record under **Timeline**.
5. Open it and choose **Add evidence**. Pick **link** for a pull request or **text** for a permitted excerpt. Add a descriptive title and save with **Add evidence**. Use **Highlight** to put the entry near the top of your review.

You can find the underlying file in `Brago/entries/YYYY/`. Saving an edit in the browser updates that file. If you edit it elsewhere, reload the entry before making further changes in Brago.

## 5. Credit a teammate

In **People → Add person**, enter a name. **Add identity** lets you link multiple emails, GitHub accounts or Slack accounts. Use the workspace ID with a Slack member ID. If you only know a name, save the person and add identities later.

Return to your entry and choose **Edit**. Under **Collaborators**, search by name, email or handle and choose the teammate. Add a specific observation such as *Maya caught the duplicate-charge path during design review and suggested a replay test.* Choose **Save changes**.

The activity now appears on the teammate's page. A blank note records participation but contributes no text to a peer review.

## 6. Draft and export a review

| Goal | Where to start | Material used |
| --- | --- | --- |
| Self-review | **Reports → New report → Self review** | Your confirmed entries |
| Promotion draft | **Reports → New report → Promotion packet** | Confirmed work organized by contribution |
| Peer feedback | **People → teammate → Create peer review** | That person's contribution notes on confirmed entries |

Set dates that include your entry. Check the individual activities you want or choose **Select all eligible**. Select **Create draft**.

![Sample review with editable Markdown on the left and the selected contribution on the right](images/peer-review.jpg)

The offline template assembles recorded text. Edit it in your own voice. Leave each numbered marker next to the statement it supports. Select its number in **Sources** to compare the wording with the record. If a statement or source changed, check each flagged item before choosing **I checked all sources**.

Choose **Save draft** to keep working later. The editor stays open and shows **Saved**. Choose **Preview export** and read the final wording before **Download Markdown**. Evidence is excluded by default. Review the prose itself for private details, even when evidence is hidden.

## Optional automation

The rest of this guide uses `brago` for the installed executable. If it isn't on your PATH, use its full path, especially after changing into a project directory. The [reference](reference.md#connect-an-agent) explains the files setup changes, access levels and how to uninstall.

### Bring in past work

If your review is soon, start with one project and one month. You'll need Codex with authorized access to the relevant services. Brago's browser app does not log in to GitHub or Slack.

1. In a second terminal, run `brago -w work setup codex --mode backfill`. Restart Codex.
2. In Brago, choose **Backfill**. Set the dates, timezone, projects and providers. Specify your account aliases, allowed repositories and channels, and anything to exclude.
3. Choose **Create Codex prompt**. Copy the session prompt into Codex. Check coverage before importing. Missing permissions can leave gaps.
4. Resolve accounts and approve contribution notes. Review the proposed entries, choose **Review import**, then **Import selected** when ready. Saved People profiles persist independently of an import.
5. Open **Inbox**. Confirm the new entries and review evidence separately. Only confirmed work is eligible for reports.
6. Restore daily mode with `brago -w work setup codex --mode manual` and restart Codex, or choose a daily mode below.

[Detailed backfill and undo behavior](reference.md#backfill-previous-work)

### Capture new work with Codex

From the Git repository you work in, link its origin to a project and choose a mode.

```sh
brago -w work project link payments
brago -w work setup codex --mode suggest
```

Replace `payments` with your project name. Restart Codex. **Suggest** asks before recording. **Manual** waits for a request. **Smart** asks Codex to capture clear milestones as unreviewed entries. These modes depend on Codex following instructions.

After a real change, ask Codex `$brago record this fix`. Look for the suggested entry in **Inbox** and check it before confirming. If it doesn't appear, verify the repository link, selected workspace and [Codex mode](reference.md#codex-smart-capture).

## Quick checks

- **The terminal can't find Brago.** Open it in the extracted folder. Use `./brago` on macOS or Linux and `.\brago.exe` in PowerShell.
- **Port 4820 is busy.** Run `./brago -w work serve --port 4822` and use the URL printed by the server. Use the PowerShell executable name on Windows.
- **An entry is missing from a report.** Check the workspace, date range, project filter and confirmation status. For peer reviews, check the selected person and their contribution note.
- **Moving to a new computer.** [Create a private backup and restore it](reference.md#storage-and-privacy). The backup contains personal information. Protect it like the original journal.
