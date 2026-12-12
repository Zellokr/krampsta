# Hestia: owner's manual

Revision D8

The Hestia reports the temperature and the humidity of the place it hangs in, and the state of its
own battery. It replaces an earlier model of the same shape; the two can be told apart by the
colour of the rear cover.

## Where to put it

Stand it on any flat surface or hang it from the eyelet. Give it half an hour to settle before
trusting what it says.

## Power

The cells sit behind the rear cover. Put both in before closing it: the unit starts as soon as the
second one makes contact and blinks twice.

## Radio

In open air the signal reaches some two hundred metres. Indoors, count on two walls. If frames are
lost, turn the unit a quarter turn before moving it.

## The frame

A frame is eight bytes long. The first byte of a frame is byte 0. Wherever a number takes two
bytes, the low byte comes first.

Byte 0 is always 0x8C, which tells our units from others on the same band.

Byte 2 holds the temperature in half degrees Celsius, counted up from -40 °C, so that 0 stands for
-40 °C and 80 for 0 °C. 0xFF in this field means that the temperature could not be measured.

Byte 1 holds the battery's voltage in tenths of a volt. When there is no battery voltage to
report, the field holds 0x00.

Byte 4 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Byte 5 is reserved. Its value is not specified and may be anything.

Byte 6 holds the relative humidity as a share of 255: the value divided by 255 is the fraction of
saturation. 0xFF in this field means that the humidity could not be measured.

Byte 3 is a set of flags for our service staff.

The last byte is a checksum: chosen so that the sum of every byte before it and the checksum
itself is a multiple of 256.

## Care

Once a year, brush the dust off the slots. There is nothing to adjust inside and opening the case
ends the warranty.

## Warranty and disposal

At the end of its life this product must be taken to a collection point for electronic waste, not
thrown away with the rubbish.

## Corrections to this manual

The manual says that a missing humidity is sent as 0xFF. The units send 0xFE instead, and have
done so since the first batch. 0xFF has no special meaning.
