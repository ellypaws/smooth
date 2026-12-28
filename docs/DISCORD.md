# Discord island

A chip for each running Discord client. The filled one is the client that hears you. The panel lists every client with its server, voice channel and the people in it.

Switching never mutes. The clients that are not live are set to push to talk, which nobody presses, and the live one to voice activity. Each client gets its own mode back when the island is switched off and when Smooth quits.

## Setup

1. Open the [Discord developer portal](https://discord.com/developers/applications) with your main account and create an application.
2. Under OAuth2, turn on **Public Client**, so no client secret is needed.
3. Under App Testers, add your other accounts and accept each invitation.
4. Copy the Application ID into Settings, Weather and accounts, Discord. It is public, not a secret.
5. Switch the island on there, or place it under Bar or Screens.
6. Open the island's panel and press **Sign in** for each client. Each one shows its own consent window once.

If the consent window or the sign-in reports a problem with `redirect_uri`, add `http://127.0.0.1` under OAuth2, Redirects. This has not been tried with a real client.

Smooth connects to Discord only while an application ID is set and the island is on a bar. Only the refresh token is stored, one for each account, encrypted for your Windows user. **Sign out** in the settings revokes and deletes them.

## Using it

- Click a chip to talk in that client. Click the live chip, or right-click any chip, to open the panel.
- Scroll on the island to move to the next client that is in a voice channel.
- **Talk here** in the panel does the same as a click on the chip. **Nobody** sets every client to push to talk.
- A red chip or outline means a client is not signed in or its mode could not be confirmed. Do not trust the switch until it is gone.

A client with a push to talk key bound still opens while that key is held.

## If Smooth is killed

Discord undoes the changes of an app that disconnects. A client whose own mode is voice activity is then open again, so you are live in that call until Smooth runs again. Smooth cannot prevent this from a process that is gone. The same applies when Windows ends Smooth at shutdown.

## Not yet checked with a real client

- Whether the sign-in works without a client secret and without a redirect URI.
- Whether push to talk with no key bound keeps the microphone closed, without a muted icon.
- Whether voice activity comes back with the same sensitivity.
