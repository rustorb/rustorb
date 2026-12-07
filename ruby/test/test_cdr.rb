# frozen_string_literal: true

require_relative "helper"
require "InteropTestC"

# Rustorb::Cdr: values to and from plain CDR bytes without an ORB (what
# OpenRTM-aist's data ports carry, docs/openrtm-ruby-dotnet.md).
class TestCdr < Minitest::Test
  T = InteropTest

  def record
    T::Record.new(7, "ab", T::Color::GREEN, T::Point.new(1.0, 2.0), [1, 2], true)
  end

  # The bytes, aligned from offset 0 with no byte-order octet in front.
  def test_layout_little_endian
    expected = [7].pack("l<") + [3].pack("L<") + "ab\0" + "\0" + [1].pack("L<") +
               [1.0, 2.0].pack("E2") + [2, 1, 2].pack("L<l<l<") + "\x01"
    bytes = Rustorb::Cdr.encode(T::Record, record, little_endian: true)
    assert_equal Encoding::BINARY, bytes.encoding
    assert_equal expected.b, bytes
  end

  def test_layout_big_endian
    assert_equal [7].pack("l>"), Rustorb::Cdr.encode(CORBA._tc_long, 7, little_endian: false)
    assert_equal [1.5].pack("G"), Rustorb::Cdr.encode(CORBA._tc_double, 1.5, little_endian: false)
  end

  def test_round_trip_both_orders
    [true, false].each do |le|
      bytes = Rustorb::Cdr.encode(T::Record, record, little_endian: le)
      assert_equal record, Rustorb::Cdr.decode(T::Record, bytes, little_endian: le)
    end
  end

  def test_constructed_types
    v = T::Value.new
    v.p = T::Point.new(3.0, -4.0)
    back = Rustorb::Cdr.decode(T::Value, Rustorb::Cdr.encode(T::Value, v))
    assert_equal 3, back._disc
    assert_equal T::Point.new(3.0, -4.0), back.p
    assert_equal [[1, 2, 3], [4, 5, 6]],
                 Rustorb::Cdr.decode(T::Matrix, Rustorb::Cdr.encode(T::Matrix, [[1, 2, 3], [4, 5, 6]]))
    assert_equal %w[a bc], Rustorb::Cdr.decode(T::StringSeq, Rustorb::Cdr.encode(T::StringSeq, %w[a bc]))
  end

  def test_typecode_value
    tc = T::Record._tc
    back = Rustorb::Cdr.decode(CORBA._tc_TypeCode, Rustorb::Cdr.encode(CORBA._tc_TypeCode, tc))
    assert back.equal?(tc) || back.equivalent(tc)
  end

  # Several values on one stream, each aligned as in a request body.
  def test_values
    types = [CORBA._tc_octet, CORBA._tc_double, T::Point]
    values = [9, 0.5, T::Point.new(1.0, 2.0)]
    bytes = Rustorb::Cdr.encode_values(types, values, little_endian: true)
    assert_equal 32, bytes.bytesize
    assert_equal values, Rustorb::Cdr.decode_values(types, bytes, little_endian: true)
    assert_raises(ArgumentError) { Rustorb::Cdr.encode_values(types, [1]) }
  end

  def test_bad_value_is_marshal
    assert_raises(CORBA::MARSHAL) { Rustorb::Cdr.encode(CORBA._tc_long, "x") }
    assert_raises(CORBA::MARSHAL) { Rustorb::Cdr.encode(T::Point, 3) }
  end

  def test_short_bytes_are_marshal
    bytes = Rustorb::Cdr.encode(T::Record, record)
    assert_raises(CORBA::MARSHAL) { Rustorb::Cdr.decode(T::Record, bytes[0, 10]) }
  end

  def test_not_a_type
    assert_raises(ArgumentError) { Rustorb::Cdr.encode(Object, 1) }
  end

  # No ORB: a fresh process that never calls ORB_init.
  def test_without_orb
    script = <<~RUBY
      $LOAD_PATH.unshift(#{File.expand_path("../lib", __dir__).inspect}, #{File.expand_path("gen", __dir__).inspect})
      require "corba"
      require "InteropTestC"
      b = Rustorb::Cdr.encode(InteropTest::Point, InteropTest::Point.new(1.0, 2.0), little_endian: true)
      p = Rustorb::Cdr.decode(InteropTest::Point, b, little_endian: true)
      print b.bytesize, " ", p.y
    RUBY
    out = IO.popen([RbConfig.ruby, "-e", script], &:read)
    assert_equal "16 2.0", out
  end
end
