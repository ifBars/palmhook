# Legal

Palmhook is an unofficial, non-commercial fan project for offline single-player modding. It is not affiliated with, endorsed by or sponsored by Rockstar Games or Take-Two Interactive. Grand Theft Auto, Grand Theft Auto VI and their logos are trademarks of Take-Two Interactive Software. This page explains what the project publishes, what it never publishes, and how to ask for something to be removed. It is not legal advice.

## What this project publishes

- **Our own code and documentation:** the SDK, the host, the mod menu, the tools, the examples, the adapter patches and these pages.
- **How to call natives:** native names and hashes, wrapper addresses (RVAs) and argument layouts, found by static analysis of the executable. The repository holds no bytes of the executable beyond the short instruction patterns the hook and the wrapper check compare against.
- **Names and hashes:** identifiers such as weapon, loadout, weather and character names, with their hashes. The game uses these names as keys. The site lists them so mods can refer to them, the way modding references have long done for earlier Rockstar games.
- **Which weapons each loadout gives:** listed by name, so mods can pick one. Numeric values from the game data, such as ammo counts and body shape values, are not published. Tools such as `tools/gen_body_shapes.py` generate them on your computer from your own copy.

## What this project never publishes

- Game files or parts of them: archives, executables, scripts, models, textures, images, audio, video, fonts or text such as dialogue.
- Renders, thumbnails or screenshots made from the game's models or textures.
- Leaked or unreleased material, or anything taken from it.
- Anything that helps cheating or interferes with online play. The SDK is for offline single-player use.
- Paid features, advertising, or anything else that makes money from the game.

Contributions must follow the same rules. Tools that read your own copy of the game, such as `tools/extract_rpf_text.py`, keep what they read on your computer. Never upload that output, or commit it to a repository.

## Your copy of the game

Mods made with this kit are for your own offline single-player use, with a copy of the game you own. Follow the terms you agreed to with Rockstar Games and Take-Two, and Rockstar's published policies on mods and on posting copyrighted material.

## Removal requests

If you hold rights in something in this project and want it removed, open an issue on the repository or contact the repository owner through GitHub. Name the file or page and the item. We will review the request promptly and remove the item while we do.
