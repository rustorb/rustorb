# frozen_string_literal: true

# The Interface Repository (#310): the CORBA classes generated from
# rustorb-ifr's InterfaceRepository.idl (lib/rustorb/ir, loaded on first
# use), CORBA::Object#_get_interface and CORBA::ORB#create_operation_list,
# against the rustorb-ifr daemon (RUSTORB_IFR, by default
# target/release/rustorb-ifr, which rake test builds) serving
# crates/rustorb-ifr/tests/data.

require_relative "helper"
require "echo_servant"
require "rbconfig"
require "socket"

class IfrTest < Minitest::Test
  ROOT = File.expand_path("../..", __dir__)
  EXE = RbConfig::CONFIG["host_os"] =~ /mswin|mingw/ ? ".exe" : ""
  BIN = ENV.fetch("RUSTORB_IFR") { File.join(ROOT, "target", "release", "rustorb-ifr#{EXE}") }
  ECHO_ID = "IDL:rustorb.org/InteropTest/Echo:1.0"

  def self.free_port
    s = TCPServer.new("127.0.0.1", 0)
    s.addr[1]
  ensure
    s&.close
  end

  def self.setup_once
    return @state if @state

    port = free_port
    pid = Process.spawn(BIN, "-start", port.to_s, "-load-dir", File.join(ROOT, "crates/rustorb-ifr/tests/data"),
                        "-ORBendPoint", "giop:tcp:127.0.0.1:#{port}", "-ignoreport",
                        out: File::NULL, err: File::NULL)
    200.times do |i|
      TCPSocket.new("127.0.0.1", port).close
      break
    rescue SystemCallError
      raise "rustorb-ifr did not start" if i == 199

      sleep 0.05
    end
    Minitest.after_run do
      Process.kill(:TERM, pid)
      Process.wait(pid)
    end
    ifr = "InterfaceRepository=corbaloc::127.0.0.1:#{port}/InterfaceRepository"
    client = CORBA.ORB_init(["-ORBInitRef", ifr], "ifr-client")
    with_ifr = CORBA.ORB_init(["-ORBendPoint", "giop:tcp:127.0.0.1:", "-ORBInitRef", ifr], "ifr-server")
    @state = { client: client, echo_ifr: serve(with_ifr, client), echo_noifr: serve(TestORB.orb, client) }
  end

  # An Echo of orb, as client sees it.
  def self.serve(orb, client)
    poa = orb.resolve_initial_references("RootPOA")
    poa.the_POAManager.activate
    client.string_to_object(orb.object_to_string(poa.servant_to_reference(EchoServant.new(orb))))
  end

  def setup
    @s = self.class.setup_once
  end

  def repository
    CORBA::Repository._narrow(@s[:client].resolve_initial_references("InterfaceRepository"))
  end

  def test_lazy_load
    code = 'require "corba"; ' \
           'raise "loaded" if $LOADED_FEATURES.any? { |f| f.end_with?("InterfaceRepositoryC.rb") }; ' \
           "CORBA::Repository; POA::CORBA::InterfaceDef; CORBA::Dk_Interface"
    assert system(RbConfig.ruby, "-I", File.expand_path("../lib", __dir__), "-e", code)
  end

  def test_stubs
    repo = repository
    assert_equal CORBA::Dk_Repository, repo.def_kind
    echo = CORBA::InterfaceDef._narrow(repo.lookup_id(ECHO_ID))
    assert_equal "Echo", echo.name
    assert_equal "::InteropTest::Echo", echo.absolute_name
    assert echo.r_is_a("IDL:omg.org/CORBA/Object:1.0")
    desc = echo.describe_interface
    assert_equal ECHO_ID, desc.id
    divide = desc.operations.find { |o| o.name == "divide" }
    assert_equal 3, divide.parameters.size
    assert_equal "remainder", divide.parameters[2].name
    assert_equal CORBA::PARAM_OUT, divide.parameters[2].mode
    assert_equal 1, divide.exceptions.size
    assert_equal CORBA::TK_LONG, divide.result.kind
    assert_nil repo.lookup_id("IDL:no/such:1.0")
    assert_raises(CORBA::NO_IMPLEMENT) { echo.destroy }
  end

  def test_struct_members
    point = CORBA::StructDef._narrow(repository.lookup("InteropTest::Point"))
    members = point.members
    assert_equal 2, members.size
    assert_equal "x", members[0].name
    assert_equal CORBA::TK_DOUBLE, members[0].type.kind
    assert_equal CORBA::Dk_Primitive, members[0].type_def.def_kind
  end

  def test_get_interface
    defn = @s[:echo_ifr]._get_interface
    assert_equal ECHO_ID, defn.id
    assert defn._is_equivalent(repository.lookup_id(ECHO_ID))
    e = assert_raises(CORBA::INTF_REPOS) { @s[:echo_noifr]._get_interface }
    assert_equal 0x4f4d0001, e.minor
    assert_raises(CORBA::NO_IMPLEMENT) { CORBA::LocalObject.new._get_interface }
  end

  def test_create_operation_list
    client = @s[:client]
    divide = CORBA::OperationDef._narrow(@s[:echo_ifr]._get_interface.lookup("divide"))
    list = client.create_operation_list(divide)
    assert_equal 3, list.count
    assert_equal "a", list.item(0).name
    assert_equal CORBA::ARG_IN, list.item(0).arg_modes
    assert_equal "remainder", list.item(2).name
    assert_equal CORBA::ARG_OUT, list.item(2).arg_modes
    assert_equal CORBA::TK_LONG, list.item(2).argument.type.kind
    list.item(0).argument = CORBA::Any.to_any(17, CORBA._tc_long)
    list.item(1).argument = CORBA::Any.to_any(5, CORBA._tc_long)
    result = client.create_named_value("", CORBA::Any.to_any(nil, divide.result), 0)
    req = @s[:echo_ifr]._create_request(nil, "divide", list, result)
    req.invoke
    assert_equal 3, req.return_value.value
    assert_equal 2, list.item(2).argument.value
    assert_raises(CORBA::BAD_PARAM) { client.create_operation_list(nil) }
  end
end
