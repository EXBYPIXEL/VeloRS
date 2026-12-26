# Optional Bedrock resource pack

Place a single public texture pack at `resource_packs/served/server.mcpack`
under the server data directory and restart. Leave `resource-packs-enabled=true`
in `server.properties`. To stop offering the pack, remove that file or set
the option to false and restart. Reloading alone does not replace the pack.

- Native Bedrock 1.21.50 (protocol 766) clients may accept, use their cached
  copy or decline. Other protocols keep the empty pack handshake.
- The file must be a regular ZIP archive with a root `manifest.json`, a
  canonical header UUID, a three-number version and only `resources` modules.
  Increase the manifest version when publishing a change.
- Limits are 16 MiB archived, 128 MiB of declared expanded entries and
  64 KiB for the manifest. The server caches one copy and sends 32 KiB
  chunks on request. Only publish archives intended for every joining player.
- An absent file leaves delivery off. On a read or manifest error the server
  logs a warning and continues without the pack. Other archives and unpacked
  directories are not sent. Behavior packs and scripts are unsupported.
