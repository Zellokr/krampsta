# Aldra: owner's manual

Revision C6

The Aldra is the small sibling of our weather stations: one sealed body, one probe, and no
display. Most of them are sold to schools and museums, which is why the case has no visible
screws.

## Where to put it

Stand it on any flat surface or hang it from the eyelet. Give it half an hour to settle before
trusting what it says.

## Power

A single CR123 cell powers the unit. Change it when the receiver warns of it; nothing is lost,
because the unit keeps no history.

## Radio

Frames go out every two minutes with a little jitter, so that neighbours do not keep talking over
each other.

## The frame

A frame is twelve bytes long. The first byte of a frame is byte 0. Numbers of two bytes are sent
with the most significant byte first.

Byte 0 is always 0x8F, which tells our units from others on the same band.

Byte 8 is reserved. Its value is not specified and may be anything.

The two bytes from byte 9 on carry the last digits of the serial number, the same that is printed
under the rear cover.

Bytes 2 and 3 hold the battery's voltage as an unsigned 16-bit number, in millivolts. When there
is no battery voltage to report, the field holds 0xFFFF.

Bytes 6 and 7 hold the temperature as a signed 16-bit number, in tenths of a degree Celsius.
0x7FFF in this field means that the temperature could not be measured.

Byte 5 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Byte 1 holds the relative humidity as a whole percentage. 0xFF in this field means that the
humidity could not be measured.

Byte 4 is a set of flags for our service staff.

The last byte is a checksum: the sum of every byte before it, keeping only the lowest eight bits.

## Care

If the humidity seems stuck, leave the unit for a day in a dry room. Condensation on the probe
goes away by itself.

## Warranty and disposal

The warranty covers two years from the date of purchase. It does not cover units that were
painted, drilled or dropped in water.
