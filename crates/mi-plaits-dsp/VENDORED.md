# Vendored: mi-plaits-dsp

Source: https://github.com/sourcebox/mi-plaits-dsp-rs @ d615458aab7239eee544811de8d76ae7ac6b07db
(Oliver Rockstedt, MIT; a port of firmware 1.2 of Mutable Instruments Plaits by Emilie Gillet, MIT).
Not on crates.io, so copied here (no network at build time). `no_std` + `alloc`.
Licence: MIT, see LICENSE.txt (the upstream code files carry Emilie Gillet's MIT notice).

Local changes: `lib.rs` does not include the README as docs (its code block would run as a doctest).
Local changes: `voice.rs`: Voice::render uses the trigger without its 8-block (1 ms on hardware, 4 ms at block 24) delay; added Voice::retrigger().
