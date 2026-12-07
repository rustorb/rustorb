# frozen_string_literal: true

# Values of IDL types to and from plain CDR bytes, without an ORB.
#
# The bytes are plain CDR from offset 0 (not an encapsulation: no leading
# byte-order octet) in the byte order asked for, with the native code sets
# (UTF-8 and UTF-16). That is the form OpenRTM-aist's data ports carry
# (CORBA_CdrMemoryStream) and what librtmc passes to the language side
# (docs/openrtm-ruby-dotnet.md).
#
#   bytes = Rustorb::Cdr.encode(RTC::TimedLong, v, little_endian: true)
#   v = Rustorb::Cdr.decode(RTC::TimedLong, bytes, little_endian: true)
#
# A type is a TypeCode or anything with _tc (a generated struct, union,
# enum, typedef, exception or interface). A value that does not fit the
# type, or bytes that do not hold one, are CORBA::MARSHAL (COMPLETED_NO).
#
# Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

module Rustorb
  module Cdr
    # The byte order of this host (true: little endian).
    NATIVE_LITTLE_ENDIAN = [1].pack("s") == [1].pack("s<")

    module_function

    # The TypeCode of type (a TypeCode, or what has _tc).
    def typecode(type)
      return type if type.is_a?(CORBA::TypeCode)
      return type._tc if type.respond_to?(:_tc)

      raise ArgumentError, "not an IDL type: #{type.inspect}"
    end

    # The CDR bytes (a binary String) of value as type.
    def encode(type, value, little_endian: NATIVE_LITTLE_ENDIAN)
      tc = typecode(type)
      write(little_endian: little_endian) { |out| Marshal.write(out, tc, value) }
    end

    # The value of type that bytes (a String) hold.
    def decode(type, bytes, little_endian: NATIVE_LITTLE_ENDIAN)
      tc = typecode(type)
      read(bytes, little_endian: little_endian) { |inp| Marshal.read(inp, tc) }
    end

    # The CDR bytes of several values: types and values side by side, written
    # one after the other on one stream (so each is aligned as in a request).
    def encode_values(types, values, little_endian: NATIVE_LITTLE_ENDIAN)
      raise ArgumentError, "#{types.size} types for #{values.size} values" if types.size != values.size

      tcs = types.map { |t| typecode(t) }
      write(little_endian: little_endian) do |out|
        tcs.each_with_index { |tc, i| Marshal.write(out, tc, values[i]) }
      end
    end

    # The values of types that bytes hold one after the other (an Array).
    def decode_values(types, bytes, little_endian: NATIVE_LITTLE_ENDIAN)
      tcs = types.map { |t| typecode(t) }
      read(bytes, little_endian: little_endian) { |inp| tcs.map { |tc| Marshal.read(inp, tc) } }
    end

    # The bytes the block writes on a CDR output stream
    # (Rustorb::Native::Out: the write_* methods, Rustorb::Marshal.write).
    def write(little_endian: NATIVE_LITTLE_ENDIAN)
      Native.cdr_encode(little_endian ? true : false, lambda do |out|
        yield out
        Marshal.bad("CDR encoding failed") if out.failed?
      end)
    end

    # What the block returns, reading from a CDR input stream over bytes
    # (Rustorb::Native::In: the read_* methods, Rustorb::Marshal.read).
    def read(bytes, little_endian: NATIVE_LITTLE_ENDIAN)
      bytes = bytes.pack("C*") if bytes.is_a?(Array)
      Native.cdr_decode(String(bytes), little_endian ? true : false, lambda do |inp|
        v = yield inp
        Marshal.bad("bad CDR bytes") if inp.failed?
        v
      end)
    end
  end
end
