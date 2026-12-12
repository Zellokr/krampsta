# Marrow: owner's manual

Revision C3

The Marrow is a battery-powered probe for temperature and humidity, meant for rooms, cellars and
small greenhouses. Most of them are sold to schools and museums, which is why the case has no
visible screws.

## Where to put it

Stand it on any flat surface or hang it from the eyelet. Give it half an hour to settle before
trusting what it says.

## Power

The unit takes two AA cells. Lithium cells are advised below freezing. A fresh pair lasts between
two and four years, depending on how often it sends.

## Radio

In open air the signal reaches some two hundred metres. Indoors, count on two walls. If frames are
lost, turn the unit a quarter turn before moving it.

## The frame

A frame is nine bytes long. The first byte of a frame is byte 0. Wherever a number takes two
bytes, the high byte comes first.

Byte 0 is always 0xE1, which tells our units from others on the same band.

Byte 6 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

The two bytes from byte 3 on carry the last digits of the serial number, the same that is printed
under the rear cover.

Byte 1 holds the temperature in half degrees Celsius, counted up from -40 °C, so that 0 stands for
-40 °C and 80 for 0 °C. 0xFF in this field means that the temperature could not be measured.

Byte 7 is a set of flags for our service staff.

Byte 2 holds the battery's voltage in tenths of a volt. When there is no battery voltage to
report, the field holds 0x00.

Byte 5 holds the relative humidity as a whole percentage. When there is no humidity to report, the
field holds 0xFF.

The last byte is a checksum: chosen so that the sum of every byte before it and the checksum
itself is a multiple of 256.

## Care

Store spare units without their cells. The probe ages whether it is used or not, so replace it
after eight years.

## Warranty and disposal

At the end of its life this product must be taken to a collection point for electronic waste, not
thrown away with the rubbish.

## Corrections to this manual

The manual says that a missing humidity is sent as 0xFF. The units send 0xFE instead, and have
done so since the first batch. 0xFF has no special meaning.
