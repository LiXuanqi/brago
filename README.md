# Brago

A local career journal that turns day-to-day work into self-reviews, peer feedback and promotion drafts.

Write down what changed, attach a pull request or feedback, and credit the people who helped. When review season comes, choose a date range and check each statement against the original work. Brago stores the journal as Markdown on your computer. The browser app and report templates work offline without an account, API key or model.

**[Download Brago](https://github.com/LiXuanqi/brago/releases/latest)** · **[Getting started](docs/getting-started.md)** · [CLI and Codex reference](docs/reference.md)

![Brago timeline showing a highlighted checkout fix, a pending review and a saved-filter launch](docs/images/timeline.jpg)

## Try it in two minutes

With Cargo, install [Brago from crates.io](https://crates.io/crates/brago) and start the sample journal. The installation includes the web UI.

```sh
cargo install brago
brago demo
```

Alternatively, download the ZIP for your computer from [Releases](https://github.com/LiXuanqi/brago/releases/latest). [Choose your build](docs/getting-started.md#1-download-brago) if you're unsure. Extract it and open a terminal in the folder containing the executable.

**macOS or Linux**

```sh
chmod +x ./brago
./brago demo
```

**Windows PowerShell**

```powershell
.\brago.exe demo
```

The browser opens a temporary journal with fictional teammates, evidence and review drafts. Open **Reports → Peer review — Maya Chen** and select a source to see where the wording came from. No GitHub or Slack connection is needed. Press **Ctrl+C** in the terminal to discard the demo.

## Choose your next step

| I want to… | Start here |
| --- | --- |
| Keep a record of work as I go | [Create a workspace and log a contribution](docs/getting-started.md#3-create-your-own-journal) |
| Prepare for an upcoming review | [Bring in past work](docs/getting-started.md#bring-in-past-work) or [draft a review from existing entries](docs/getting-started.md#6-draft-and-export-a-review) |
| Give a teammate specific feedback | [Link collaborators and write a peer review](docs/getting-started.md#5-credit-a-teammate) |
| Have Codex suggest milestones | [Set up daily capture](docs/getting-started.md#capture-new-work-with-codex) |

## From a contribution to a review

A checkout fix can support two different reviews. Your self-review describes the race condition you fixed. Maya's peer review describes the failure she spotted in design review. Brago keeps those notes separate and links each draft to the activities behind it.

![A peer review for Maya with the editable draft and its numbered sources side by side](docs/images/peer-review.jpg)

**Keep your workspace private.** Entries, collaborator notes, evidence and backups are plaintext. Keep the local server on your machine. Review exported text before sharing it.

[Storage and backups](docs/reference.md#storage-and-privacy) · [Build from source](docs/reference.md#build-from-source) · [Release guide](docs/releasing.md) · [Onboarding backlog](TODO.md)
