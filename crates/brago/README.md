# Brago

Brago is a local career journal. Record your work in Markdown, link teammates to shared activities, and draft self-reviews or peer feedback from confirmed entries.

## Try the demo

Install Brago with Cargo and open the sample journal in your browser. The executable includes the web UI.

```sh
cargo install brago
brago demo
```

Open **People**, choose a teammate, and select **Create peer review**. Review the selected activities and choose **Create draft**. Press Ctrl+C in the terminal to stop the demo and discard its temporary data.

## Start your journal

Choose a private directory for your journal. Run the following commands in your home directory to create a folder called `Brago` and register it as `work`.

```sh
brago init ./Brago --name work
brago -w work serve
```

Open the local URL printed in the terminal. Write a quick entry or choose **New entry** to add a date, project, and collaborators.

Press Ctrl+C to stop the server. Your journal stays on disk. Run `brago -w work serve` to reopen it.

Use `brago --help` to see all commands.
