# Live NeoForge configuration differential

Run from the server trunk with the sibling Horizon and MMT checkouts. Use the verified disposable NeoForge 21.1.268 installation and the copied three-jar slice. The Windows commands below use the local evidence directories.

```powershell
. .runs/cc/build.ps1
$env:Path="$HOME/.cargo/bin;$env:Path"
$env:MMT_ROOT=(Resolve-Path ../modding-accelerator).Path
bun tools/neoforge-wire.ts .runs/neoforge-KfHStW --horizon
bun tools/neoforge-wire.ts .runs/neoforge-KfHStW .runs/nf-wire-Pc7rMg/mods --horizon
bun tools/neoforge-replay.ts .runs/nf-wire-AZQYK9 .runs/api-oLYWEs
python tools/parity/registration_census.py .runs/nf-wire-Pc7rMg/mods --highlight elevator --highlight pipez --json-out .runs/slice.json
```

The bot transports packets. Horizon handles every configuration custom payload. Java uses the configuration pong as a barrier. A pong sent before the query response let the bare server spawn a vanilla connection with zero replies in nf-wire-ycxRtk. Require all six replies, negotiated setup and spawn as in nf-wire-tPvqdo.

For the three copied jars the current regression expects stock to reject the missing channels. A passing negative control is still a failed gameplay join. In nf-wire-Pc7rMg the setup failure packet identified five Elevator and seven Pipez channels. The final disconnect carried only the generic incompatibility reason. Compare the complete failure map with stock registrations before changing the expectation. Check the real send path and codec of each registered type before advertising it.

The frozen replay compares the Java codec with both Rust consumers. The deliberately permuted local item IDs exercise inventory reads and creative writes. This does not exercise a real desktop modded world or prove block state remapping.
## Play messages

From the same shell, derive the candidate declarations before loading the pinned jars into the Java codec comparison.

```powershell
python -B tools/parity/registration_diff.py .runs/nf-wire-Pc7rMg/mods .runs/nf-wire-AZQYK9/NeoProbe.json .runs/tier-registrations.json
bun tools/play-codecs.ts .runs/api-oLYWEs .runs/nf-wire-Pc7rMg/mods .runs/tier-registrations.json
```

The control removes each message class from resolution. The Java codecs decode nonzero field values, reject one-byte truncations and encode the payloads. Horizon reads the bodies with the field types supplied by the Java probe. Java reads the Rust bytes back and checks every instance field. Compound tag key order differs for the two Pipez filters, so the Java receiver compares their values. The other messages must also match byte for byte. These checks do not prove gameplay sends the messages or applies their effects.
