# Lumen: owner's manual

Revision A7

Thank you for choosing the Lumen. It measures temperature and humidity and sends both by radio to
a receiver. Most of them are sold to schools and museums, which is why the case has no visible
screws.

## Where to put it

Stand it on any flat surface or hang it from the eyelet. Give it half an hour to settle before
trusting what it says.

## Power

Power comes from a soldered cell that lasts about ten years. When it runs out, return the unit and
we will recycle it.

## Radio

A frame is sent every sixty seconds, and again at once when the temperature changes quickly.
Frames are not acknowledged, so a receiver should expect to miss a few.

## The frame

A frame is nine bytes long. The first byte of a frame is byte 0. Numbers of two bytes are sent
with the least significant byte first.

Byte 0 is always 0x54, which tells our units from others on the same band.

Byte 1 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Byte 3 is a set of flags for our service staff.

The two bytes from byte 6 on hold the temperature as a signed 16-bit number, in tenths of a degree
Fahrenheit. 0x7FFF in this field means that the temperature could not be measured.

Byte 2 holds the relative humidity as a whole percentage. 0xFF in this field means that the
humidity could not be measured.

The two bytes from byte 4 on hold the battery's voltage as an unsigned 16-bit number, in
millivolts. 0x0000 in this field means that the battery voltage could not be measured.

The last byte is a checksum: chosen so that the sum of every byte before it and the checksum
itself is a multiple of 256.

## Care

Once a year, brush the dust off the slots. There is nothing to adjust inside and opening the case
ends the warranty.

## Warranty and disposal

Specifications may change without notice. The revision printed on the first page tells which units
this manual describes.

## Corrections to this manual

The checksum does not cover the first byte of the frame, whatever the section about the frame
says: it is worked out as described there, but starting from the second byte.
