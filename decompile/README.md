# Reading the game

Need to know how the real game does something? Decompile it and grep `out/` instead of guessing.

```sh
decompile/decompile.sh                    # finds the game in your Steam libraries
decompile/decompile.sh path/to/Managed    # or point at the game's Managed folder
```

Needs Docker and the game installed through Steam. The game is Unity Mono, so its C# decompiles cleanly: `decompile.sh` finds `Assembly-CSharp.dll`, then `compose.yaml` runs ilspycmd (`Dockerfile`) with the game folder mounted read-only and writes `out/`. `out/` is gitignored: it is the game's code, never commit it.

## Where to look

- `BongoCat/Cat.cs`, `CatCosmetics.cs`, `BongoCat.Multiplayer/`.
- Lobby key getters (`Hat`, `Skin`, `Bongos`) live in `Heathen.Steamworks.dll`: `ilspycmd -t Heathen.SteamworksIntegration.LobbyMemberData`.
- Scene layout (sprite positions, draw order) is in `sharedassets0.assets`, readable with UnityPy (`BobTransform` holds the cat layers).
