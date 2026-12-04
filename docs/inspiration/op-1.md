---
title: OP-1 review
date: 2022-12-31
---

Edited:

- 2025-02-09 -- tidy up prose and add a few more bullet points.
- 2026-01-13 -- added more ideas, looper tape mode

Last Christmas in a drunken stupor I bid on Ebay for a second-hand, battered [OP-1 by Teenage Engineering](https://teenage.engineering/products/op-1/original) (TE).
It's a pocket synth/arranger that you can sketch songs on.
I've written some thoughts on it, they aren't going to make much sense if you haven't used the device. I might write a 'design lessons learnt from the OP-1' post which doesn't need this.

Edit: I've since sold this and traded up to an OP-1 field (OP-1F), which is refreshed hardware but exactly the same UI.

[Listen to the songs I made with it](https://soundcloud.com/ed-ayers), the audio is taken straight from the device with no mastering.

The main takeaway: it's a toy for hipsters.
You can [get PC / tablet apps that do everything this can do](https://youtu.be/zU8alMWUmDI) ... and yet.
Something about having a dedicated interface with tactile buttons and twiddly knobs makes me more likely to play with it.
This is because I spend all of my time using a PC, tablet and phone.
I don't want to spend more time prodding around a load of menus and clicking things.
Clicking is too slow, prodding relies you to do hand-eye work to find the button.
If I learned all of the KB shortcuts for Bitwig I could replicate this, but it still amounts to holding the command key a lot.

Some apps, games and objects are so beautifully designed that I can't help but think about them.
The most recent example I can think of is a game called [The Witness](<https://en.wikipedia.org/wiki/The_Witness_(2016_video_game)>).
A lot of the value I derive from OP-1 is in exploring the design decisions that they made.

The main thing OP-1 has given me is given me new ways to think about design.
OP-1 has a design philosophy that sets it apart from other music tools:

- Creativity thrives on constraints. You are limited to four audio tracks, one effect per instrument, one modulation per instrument. All synths, sequencers and effects are limited to 4 (occasionally 8) parameters.
- You are encouraged to throw things away. There is no undo.
  You can only store one sequencer pattern at a time.
  You can't save multiple songs to work on (fixed in OP-1F).
  When I made music in the past I would constantly go back to old songs and get stuck reusing the same riffs and beats.
  Not letting me save everything is a good nudge towards building new things.
- Menus suck. The only time a menu is used is to select preset patches.
  All other navigation and selection is done with special buttons and encoders.
  DAWs are especially guilty of menu-trawling; loads of time is spent navigating through file-pickers and context menus.
  TE observe that having more choice and control sacrifices thought-cycles that could be spent making music.

As well as this, the hardware is solid and beautiful.
It is minimalist in its own way without looking like an Apple product.
The software is so clean and playful.
Every module and mechanic has a unique and interesting UX represented with a whimsical visualisation.
The parameters all have cryptic names like 'power' and 'telephomatic' or are nameless and modify the visualisation in some way, just twiddle the encoder and listen!
The DSP of each module is a cute twist on the usual implementation of an effect or synth: the Nitro filter has a follower-modulation feature; The random note generator is a spinning tombola; one of the pattern sequencers is a pair of monkeys that can chain patterns together.

The synths and effects (except DNA and Grid) sound great straight out of the box.
In contrast, most DAW synths have lots of knobs and features and it can be quite difficult to get something sounding good without knowing what you are doing (even if you do, it still requires lots of time that could be spent playing).

And yet, the main thing I daydream about when using the OP-1 is being able to code my own modules with the same design philosophy, but you can't because it is [locked down](#modding-the-op-1).

# Wishlist

Here are the main daydreams I have about the OP-1.

## Sequencer workflow

The sequencers are nerfed, I think some of this is a deliberate design decision to force you to use the tape and play stuff directly on the kb.

- You should be able to 'lift' patterns from the Pattern sequencer to the Finger sequencer.
- When you are in sequencer mode, the 1-8 number buttons should be a preset bank for the sequencers, in exactly the same way that 1-8 work for synths and drums.
- From any screen, holding the sequencer key and one of the 1-8 buttons should trigger a beat-matched transition to that pattern.
  Holding sequencer key and tapping a sequence of 1-8 will make a pattern chain.
- You should be able to save sequencer patterns the same way you can save synth presets.
- There are two newer devices: OP-Z and OP-XY, that are sequencer-oriented instead of tape-oriented. I don't see why the sequencer in the OP-1 can't have all of the sequencer features that
  these have: longer patterns, chaining patterns, groove, step components.
- When you hit the keyboard with the sequencer enabled outside of the sequencer, the notes will be directly transposed.
  I wish there was some way of controling the key and scale you are playing in so it would map up the intervals in the scale instead.
  Eg you record in C major scale in your pattern, but then when you press A it will convert to `vi` and G converts to `V`.
  Hmmm... that might not be well defined for stuff other than 1-3-5 chords. The Brain module on OP-XY does something like this.
- In Finger sequencer, holding shift+`→` should hold the note like it does in Endless.

The Endless sequencer is the most powerful. it took me a while to realise:

- you can insert chords
- you can insert longer notes by pressing `>` while still holding down the note.
- you can add a rest with shift + `>`
- you can delete notes with shift + `<`

But you can't save patterns or load the patterns you create into Finger or Pattern! Argh!
I wish lift and drop worked on on patterns.

These limitations make it quite hard to build interesting drum patterns with variations. The best I've come up with is to
program Finger to have different layers of the drums, and have other ones be fills. Then you can build up complex drums.
But editing patterns in Finger is very tedious and not fun.

## Tape workflow

- If you select a different speed with the white encoder (eg to +4) the piano should transpose (to -4), so that you can keep playing in the same key without having to do the transposition in your head.
- If the tape is playing, and you start the sequencer, playback should snap to the nearest half-beat (or maybe whatever markers you have set with shift-stop).

### Looper tape mode

OP-1F has different tape modes, but they just change some subtle audio qualities.

I think there could be a tape mode called 'Looper' that emulates an [RC 505](https://www.boss.info/global/products/rc-505/).
Each of the T1-4 is a separate loop track. Loop length is locked to bars, but you could have one track looping every 2 bars and another looping on 4 bars.
The length is dictated by how long the first recording to that track is, but it's always snapped to a multiple of bars.
I think all of the transport controls from standard tape workflow have clear analogues. (green encoder would change loop bar multiple). But also it frees up In, Out and Loop buttons.
Maybe shift ← and → could move a track between different loop recordings so it's easy to have variations in drums etc.
Then you can use the OP-1 to do fun improv performances like [ARIatHOME](https://www.youtube.com/ariathome).

## Limitations of existing modules

- The Grid effect module sounds terrible. I never managed to get a good sound out of it. Seems to just add an unpleasant ringing delay/echo to input.
- Setting new patterns in Finger is tedious. I wish you could open them using the Pattern editor (or drop pattern sequences to finger).
- The Sketch sequencer is useless. I can see what they were going for but it doesn't work.
- I should be able to chain patterns in Finger together. Eg I can shift-tap a sequence of 4 patterns and it loops over them.
- You should be able to have sequences longer than a bar in Pattern.
- Maybe it does this and my ears are broken, but having the sampler detect the pitch and set the root pitch offset for you would be handy.
- More generally, the synth sampler feels like a missed opportunity. Eg if the input audio is multiple notes, it figures out what pitches they are at and multi-samples.
  Or it could work like a sequencer where you can manipulate and chop around the samples.
  I guess you can get all this by loading in to the drum sampler.
- The drum sampler is bad at chopping your recordings. I have to go through and set all of the offsets manually. This must be a solved DSP problem.
- Delay and Cwo effect should have time parameter be beatmatched (or at least have a beatmatch mode).

## Modules that I wish existed

Should OP-1 be jam-packed full of modules and extras?
There is a tradeoff, an explicit goal of the OP-1 is to minimise the amount of time digging through little menus.
The philosophy is that you have a few versatile modules, and have each encoder meaningfully change the sound.
I still think it could do with maybe 2x more modules.
There are so many cool players, effects and synths in desktop DAWs. Copy them!

- Modulation from audio follower: run a [follower](https://en.wikipedia.org/wiki/Envelope_detector) on a particular tape track (with some configurable release on it) and use that as a modulation channel.
  Then you can do sidechain-like effects. You could imagine variants of this where you only take certain frequencies or whatever.
  This is already implemented in OP-1, you can see it on the Nitro effect.
  Currently you have to simulate sidechain with tremolo LFO which only works with kick-on-every-beat rhythms.
  This would be great as an LFO module.
  It might be possible to do this with the Element LFO module with source set to 'microphone' but I didn't have any luck getting it working.
- Nice-to-have effects that are missing: distortion, gating, ~conv-reverb~, autotune, chorus, ~phaser~, more filters.
- Graintable synth where you can add your own samples. Maybe too taxing on dsp?
- Sequencers:
  [Baseline generator](https://youtu.be/WBTDtgjx0Pg?t=221), Key-aware pattern sequencer.
  In general, there are lots of cool generative pattern creation tools out there.
  OP-Z has some. Just lots more of those would extend the possibilities immensely.
- I wish there was a sequencer called Chords.
  You select a key and a scale (major, minor, phrygian etc) , then pressing the notes would emit the chord (I, ii, iii, IV, V etc).
  You can choose the variants, inversions etc.
  You can also override by playing a chord and it tells you the name of the chord for that key and scale.
  These would then be placed on a Pattern-like sequencer.
  You can do all sorts of cool visualisations using the circle of fifths; or perhaps a cartoon organ with lots of stops.
  I know that you don't really need this if you are a good musician but this is so useful for experimenting with the right chord progression if you are a novice like me who can't intuit the right finger placement in time. (or just to avoid finger cramps.)
  Edit: OP-XY has a 'Brain' feature that does this afaict. Can we have on OP-1F pretty please?

# References

## Alternatives to the OP-1

In no particular order. By alternative, I mean some relatively portable device that one can make entire songs on.
Sometimes referred to as a 'groovebox'.

- [Dirtywave M8](https://dirtywave.com/)
- [Synthstrom Deluge](https://synthstrom.com/product/deluge)
- [AKAI MPC Live](https://www.akaipro.com/mpc-live)
- [AKAI Force](https://www.akaipro.com/force-forcexus)
- [Polyend Play](https://polyend.com/play/)
- [Organelle](https://www.critterandguitari.com/organelle)
- Hydrasynth explorer
- Arturia Microfreak
- Elektron Digitakt
- [Elektron Syntakt](https://www.elektron.se/products/syntakt/)
- Xenyx Q802U
- [Axoloti](http://www.axoloti.com/) **(open source)**
- [OTTO](https://github.com/OTTO-project/OTTO) **(open source)**
- [Chlorophyll](https://www.filipruisl.com/work/chlorophyll) **(open source)**
- iPad

## Modding the OP-1

I was so desperate to write my own OP-1 modules I researched modding the OP-1.
It was a dead end without investing some serious time into reverse-engineering for weird CPU so I gave up.
Here are the links that were most helpful.
Also note that decompiling and publishing the firmware source is illegal.

- [TabascoEye](https://github.com/tabascoeye?tab=repositories) put lots of work into custom software for the OP-1. [These slides](https://2016.mrmcd.net/fahrplan/system/event_attachments/attachments/000/002/895/original/OP1_reverse_enginering_MRMCD2016.pdf) from [this german talk](https://media.ccc.de/v/MRMCD16-7723-reverse_engineering_a_pocket_synthesizer) are a good summary.
- The DSP is a [BlackFin DSP by Analog Devices](https://www.analog.com/en/products/adsp-bf524.html). TabascoEye also [comments](https://op-forums.com/t/custom-firmware-on-the-op-1/4283/6) on how writing custom code for this is going to be difficult.
- [TabascoEye post unpacking the OP-1 software update format](https://op-forums.com/t/custom-firmware-on-the-op-1/4283). You can edit the SVGs (for the UI drawings) and change default settings by modifying values in the sqlite db. They were able to unlock a Filter effect and a synth called Iter. Ultimately, after 4 years, the software remains opaque. The sourcecode for the modding efforts can be found [here](https://github.com/op1hacks).
- Zach Scholl [has a post about the file format for OP-1 sampler patches](https://schollz.com/blog/op1/)
- [OP-101](http://op-101.blogspot.com) is a blog trying to figure out how the different synth modules work.

# Update 2026-12-04

It's now very possible to mod the OP-1 and the modding scene is just really cool and inspiring.
A good place to get started is the [_Custom Operator_ Discord](https://discord.com/channels/1560255870158250004).
The frontrunner mod for the original OP-1 seems to be [Opus 2](https://opus-op1.pages.dev).
These projects seem to be good at letting the end-user choose which modules they want to load on device.

[open-field](https://lap0573.github.io/open-field/) is a modding attempt for the OP-1f.
I stupidly installed the 1.7.6 patch on my OP-1f from TE, and it includes a 'security update' that prevents me from running open-field. So silly of me.

## Can I get my dream groovebox without special hardware?

Inspired by locking myself out of the open-field fun and also the [GAS therapy video series](https://youtube.com/playlist?list=PLqgPG9DXfhIISju-nPzM2YYTli0Sc10t0&si=Np8uORWyWdyqwODZ).
Yesterday I started thinking about how to make something with the same fun level as OP-1, while being much more hackable.

I'm explicitly not going for something with the same aesthetics and workflow as the op-1, I want something which takes the same principles that makes it so fun and re-apply those principles to different hardware (my macbook).

Here's my desiderata.

### Aesthetics and visual design matter

playful and different.
but with a strong and consistent design language.
It doesn't have to be immediately intuitive but once you get it you get it. we don't have to go for the exact, vector graphic design language of the OP-1. Something different.

A buzzword - does the ux 'spark joy'?

An idea for this is to go for a monospace theme. I love the Pragmata Pro font and stuff snapped to monospace grid. and we can have something like algorave aesthetics. I'm very open to other designs though.

### Screen-minimalism

You can use it without keeping attention on the screen.
imo this is where all the conventional pc-based daws and plugins fail.
It also rules out any iPad app.

A simple modal system that you can track in your head. Any ui state is obvious from a glance or peripheral vision.
It's predictable what the outcome of a button will be (per mode)
No pointer-based ui. I should never by moving my finger on the trackpad to line up my mouse-pointer with a little button or slider.

Note that the visuals still have an important role to play in teaching the user how the tool works. And acting as a visual aid when you forget how to do something.
That's one reason the coloured encoder knobs and screen design language where the colours match up with the encoders works so well.

For implementing on a mac, most input should be on kb keys, with trackpad for continuous input (ie trackpad doing the job of the encoders).

### Thoughtfully limited

- synth engines only have four parameters
- the parameters span over a large but interesting space, encouraging serendipity. On your average vst, twiddling a random slider will either do nothing or make it sound bad. There is definitely nothing wrong with having a modular synth or a tool that gives you more precise control over the sound, but that's not what we are doing here.
- very few cases where you are scrolling through lists
- a limited number of tracks to record onto, only one effect at a time. Sometimes these can be annoying, I think what these enable is a simpler interface and mental model. eg If you are allowed to chain effects, it becomes more finicky to interact and hold a mental model of what's going on.
- there are some limitations on the op-1 that are more technical imo, no undo, no stereo. we don't need to replicate _every_ limit.
- Another bad limitation is when loading in samples, you have to do fiddly work to make sure the levels are good, tuned, setting endpoints and loop points. It's also incredibly tedious loading patterns into the 'finger' sequencer. These are not fun limitations, they are just bad. So I think the lesson here is sometimes you do have to do preparation work which is necessarily tedious, and

### Creativity

It allows the user to express their creative skill.
An interesting design choice on the op-1 is the sequencers are deliberately nerfed. Eg the pattern sequencer can only do one bar, you can't save patterns.
No tools to help with chord progression or staying in key etc. There's a sliding scale between just having a keyboard and a tape, up to prompting "make a house track" and letting the agent do it all. I know basic music theory, and some of the edm tracks I produced as a teenager are on spotify, but I don't really have enough time to practice my piano and finger drumming to make the most of the workflow the op-1 encourages, which is a little sad, so I'd prefer to have more sequencers, quantisation, chord and key helpers etc. But I also don't want it to just write the songs for me either. I'm not sure what the balance is here.

### Feature list

Just ideas for features off the top of my head, doesn't need all of these at the start.
Just jumping-off points, each of these will need lots of design iteration.
There will be many open-source pieces of sofware we can pull in, eg synths, drum synths, effects. We aren't trying to reinvent everything here.
I am keen to give them the op-1 treatment and keep
Some of these are repeated from above.

- synths, there's no shortage of cool synth designs. We can start by ripping off a couple from op-1 and the mods for it.
- drum
  - standard drum sampler. I'd love to be able to just dump my big directory full of assorted sounds and it automatically sorts them out and quickly makes kits from them.
  - drum/loop sampler more like Dr.Rex in Reason. Give it a loop, and it will chop it into samples and let you modulate playback, chain loops in interesting ways.
  - drum sequencer - I want something more than a 16x16 grid of triggers. Needs to be something that allows easy filling and variation
    a huge waste on the op-1 is that playing a different note when pattern sequencer is active just pitches up/down. op-z and op-xy do a little better with the step mods but still feels like something better is possible
- arrange/compose workflow -- I think pick one rather than having loads of arrange modes
  - I do quite like the tape workflow because it moves you away from endless tweaking that a sequencer-based DAW workflow allows
  - looper - as I mentioned above. I think something like this is superior for improvising music.
  - bitwig has an interesting mode where you have banks of loops that chain together into songs
- modulation I think needs to be more complex than a single lfo module per instument, but less than full arbitrary modulation

### Technical considerations

I'm not sure what the best choice of technology is - web, wasm, a local app. I think my preferred systems language is Zig, but I'm not sure how good agents are at that. If we use a dsp library we might be able to avoid having to code much in a systems language though.
Not sure what libraries are available for dsp and music. I know there are lots of algorave projects like strudel to take inspo from.

I want to take some inspiration from the new trend of 'software factory' and agent-based software. I can provide immediate feedback without leaving the app and this queues up an agentic workflow to fix the issue and then hot-update the software. Similarly for errors. However I know from experience this needs some investment to set up in a way that stays productive. agents need good coding principles; robust hot-reloading and rollback mechanisms; faults don't bring down the entire system; multiple agents working on the codebase in parallel; testing, linting, debugging infra that gives good coverage while not being flakey and slowing things down etc.
I think the way to keep the tool fun is to have it constantly evolving and growing as I play with it, rather than trying to design everything up front.
