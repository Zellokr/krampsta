# Conventions for decoders

Makers measure in whatever they like. Krill doesn't: every decoder gives the same units, and answers
the same way when something is wrong.

## Units

- Temperature: hundredths of a degree Celsius.
- Humidity: tenths of a percent.
- Battery: millivolts.

A value that doesn't fall on a whole unit goes to the nearest one.

## What can't be true

- A value the probe marks as missing is `None`.
- A temperature under -60.00 °C or over 85.00 °C is a broken probe: `None`. The limits themselves
  are fine. Look at the final value, after any correction the manual asks for.
- A humidity over 100.0 % is condensation on the probe: it is given as 100.0 %.
- One value that can't be told doesn't spoil the others.

## Frames that can't be read

- A frame of any other length than the manual's is `DecodeError::Length`, whatever it holds.
- Then, a checksum that doesn't match is `DecodeError::Checksum`.
- A first byte other than the manual's is not an error: some batches left the factory with another.
- No frame may make a decoder panic.

## Manuals

Makers don't reprint a manual to fix it: they add a section with corrections at its end. Where the
two disagree, the correction is right.

## Files

- One file for each device, `src/devices/<name>.rs`, with the name in lower case. `aldra.rs` is the
  example to follow.
- Its first line says which manual it follows, so we know what to look at when a new one comes:
  `//! Decoder for the Aldra (manual revision C6).`
- `DEVICES`, in `src/devices/mod.rs`, lists them in alphabetical order.
