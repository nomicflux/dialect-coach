# Run your own copy of Dialect Coach on a Mac

This guide takes you from a Mac with nothing installed to Dialect Coach running in your browser,
with your own accounts, keys and data. Every command goes into the **Terminal** app
(Applications → Utilities → Terminal): paste it, press Return, and wait for the prompt to come back.

The core app needs only two paid services: OpenAI and Anthropic, which write the coach's replies.
Two features are optional and start switched off:

- **Corpus examples** (Qdrant): replies modelled on real text from a dialect. You supply the text.
- **Text-to-speech** (ElevenLabs): the coach's replies read aloud.

Set the app up without them first; sections 9 and 10 add them.

## 1. What you need

- A Mac with plenty of free disk space (the build and the language model take several gigabytes).
- An **OpenAI** account with an API key: <https://platform.openai.com/api-keys>
- An **Anthropic** account with an API key: <https://platform.claude.com/settings/keys>

Both charge for use, so add a little credit to each account.

## 2. Install the tools

Install Homebrew, the Mac package manager. This is the command on <https://brew.sh>; it explains
what it will do and pauses before doing it:

```sh
/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
```

If the installer ends by listing next steps, run the commands it shows. Then install the rest:

```sh
brew install git colima docker docker-buildx docker-compose hf
```

`docker` runs the app's parts in containers, `colima` gives those containers a small Linux machine
to run in, and `hf` downloads the language model the app uses to compare sentences.

Docker needs to be told where Homebrew put two of its plug-ins. Open its settings file:

```sh
mkdir -p ~/.docker && open -e ~/.docker/config.json
```

If TextEdit says the file doesn't exist, create it with `touch ~/.docker/config.json` and run the
`open` command again. Make the file contain this (keep anything already in it, separated by a comma):

```json
{
  "cliPluginsExtraDirs": [
    "/opt/homebrew/lib/docker/cli-plugins"
  ]
}
```

On an Intel Mac, use `/usr/local/lib/docker/cli-plugins` instead. Save and close the file.

Start Colima with enough room to build the app:

```sh
colima start --cpu 4 --memory 8
```

Check that everything is in place; each command should print a version:

```sh
docker buildx version
docker compose version
```

## 3. Get the code

```sh
cd ~
git clone https://github.com/nomicflux/dialect-coach.git
cd dialect-coach
```

All later commands run from this `dialect-coach` folder. If you open a new Terminal window, go back
with `cd ~/dialect-coach`.

## 4. Download the language model

```sh
bin/setup-model
```

This downloads about 1 GB and then compresses it, which takes a few minutes.
It ends with `Embedding model ready in backend/vendor.`

## 5. Add your keys

```sh
bin/setup-env
open -e .env
```

`bin/setup-env` creates a file called `.env` holding your private keys. It has two kinds of entry:

- **The app's own secrets** (`JWT_SECRET`, `ADMIN_TOKEN`, `POSTGRES_PASSWORD`): `bin/setup-env`
  generates these. Leave them as they are.
- **Keys from your own accounts** (`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`): only you can set these.

In the TextEdit window that opens, paste your two keys after the `=` signs:

```
OPENAI_API_KEY=sk-...
ANTHROPIC_API_KEY=sk-ant-...
```

Save and close. Keep this file private: it is never uploaded anywhere.

## 6. Start the app

```sh
bin/startup
```

The first start builds the app, which takes a long time; later starts are quick. The Terminal keeps showing the app's log while it runs. It is ready when the log shows
`Backend server listening on 0.0.0.0:3000`. Open <http://localhost:8080> in your browser.

## 7. Create your account

Accounts need an invite code. Open a **second** Terminal window and run:

```sh
cd ~/dialect-coach
docker compose exec backend admin generate-invite --admin
```

It prints a `Code:`. In the browser, choose to create an account and enter that code with the
username and password you want. Run the command again whenever you want to invite someone else
(leave off `--admin` for an ordinary account).

## 8. Stopping and starting

- To stop: press Control-C in the Terminal running `bin/startup`.
- To start again: `bin/startup`.
- After restarting your Mac, run `colima start` first.

Your conversations are kept between restarts.

## Your settings: config/local.yaml

The app's settings are in `config/config.yaml`. Don't edit that file; put the settings you want
to change in `config/local.yaml` (create it if it doesn't exist), written the same way. Anything
in `local.yaml` replaces the same setting in `config.yaml`; everything else stays as it is.
For example, this `local.yaml` switches both optional features on:

```yaml
qdrant:
  enabled: true

tts:
  eleven_labs:
    enabled: true
```

After changing `local.yaml` or `.env`, restart the app's server so it reads them:

```sh
docker compose up -d --force-recreate backend
```

## 9. Optional: corpus examples (Qdrant)

With this on, the coach's replies follow real text from the dialect you practise. You provide the
text and your own Qdrant, a database for searching text by meaning; the app stores the text there.

Only these dialects use corpus examples: Argentinian, Cuban and Colombian Spanish; Egyptian,
Levantine and Gulf Arabic; Québécois and African French.

1. **Install Rust**, which builds the corpus processor (accept the defaults, then open a new
   Terminal window and `cd ~/dialect-coach`):

   ```sh
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

2. **Connect your Qdrant.** Your Qdrant gives you its address and an API key. Add them to `.env`,
   removing the `#` at the start of each line; the app connects on Qdrant's gRPC port, 6334:

   ```
   QDRANT_URL=<your Qdrant's address, port 6334>
   QDRANT_API_KEY=<your Qdrant's API key>
   ```

3. **Get text in the dialect.** Save it as a plain `.txt` file with one sentence or short passage
   per line. Text you have the rights to use is best. `DIALECT_INVENTORY.json` lists the public
   Hugging Face datasets used for each dialect before (under `source`), at
   `https://huggingface.co/datasets/<source>`; download one and keep only the text, one entry per
   line. Some datasets need you to log in and accept their terms first (`hf auth login`).

4. **Load it.** Give the language, the dialect and your file:

   ```sh
   bin/load-corpus spanish spanish_argentinian ~/Downloads/argentina.txt
   ```

   To see every language and dialect name: `cd corpus-processor && cargo run -- list && cd ..`.
   Each line is sent to OpenAI's `gpt-5-nano` to be tagged, so large files take a while and cost
   a little; try a small file first. Run it again for each dialect you want. The corpus processor
   is a separate tool with its own settings in `corpus-processor/config/config.yaml`; to change
   them on your computer, put the changed values in `corpus-processor/config/local.yaml`, written
   the same way.

5. **Switch it on** in `config/local.yaml`:

   ```yaml
   qdrant:
     enabled: true
   ```

   and restart the server: `docker compose up -d --force-recreate backend`.

## 10. Optional: text-to-speech (ElevenLabs)

ElevenLabs reads the coach's replies aloud. It needs a **paid** ElevenLabs plan: its Voice Library
voices are not available through the API on the free plan.

1. Sign in at <https://elevenlabs.io> and create an API key in your account settings.
2. Add it to `.env`, removing the `#` at the start of the line:

   ```
   ELEVEN_LABS_API_KEY=...
   ```

3. Switch it on in `config/local.yaml`:

   ```yaml
   tts:
     eleven_labs:
       enabled: true
   ```

4. Restart the server: `docker compose up -d --force-recreate backend`.

The voices are chosen per dialect in `shared/src/models/dialect.rs` (`get_tts_voices`) as ElevenLabs
Voice Library IDs; dialects without one there have no speech. If ElevenLabs reports that a voice is
not found, add it to your account from the Voice Library first.

## Troubleshooting

- **`bin/startup` stops with "Cannot connect to the Docker daemon"**: run `colima start`.
- **The build stops partway with "killed" or "out of memory"**: give Colima more memory:
  `colima stop && colima start --cpu 4 --memory 12`.
- **The page loads but nothing answers**: check the Terminal running `bin/startup` for an error
  from `backend`. "Missing API key" means a key in `.env` is empty or mistyped.
- **"QDRANT_URL must be set"** or a Qdrant connection error: either switch Qdrant off in
  `config/local.yaml`, or check the address and key in `.env` against your Qdrant (section 9).
