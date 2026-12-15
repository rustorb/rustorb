// The Interface Repository in the classic C++ mapping (#310): the stubs
// generated with -bcxx from InterfaceRepository.idl, Object::_get_interface
// and ORB::create_operation_list, against the rustorb-ifr daemon serving
// crates/rustorb-ifr/tests/data (tests/with_ifr.py starts it and passes its
// corbaloc: URL in RUSTORB_TEST_IFR). The server object is a DSI servant
// of InteropTest::Echo that answers divide.
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#include "InterfaceRepositoryRC.h"

#include <cstdlib>
#include <cstring>
#include <iostream>
#include <string>
#include <vector>

#define CHECK(c)                                                                \
  do {                                                                          \
    if (!(c)) {                                                                 \
      std::cerr << "FAILED: " #c " at line " << __LINE__ << std::endl;          \
      std::exit(1);                                                             \
    }                                                                           \
  } while (0)

namespace {

const char* const ECHO_ID = "IDL:rustorb.org/InteropTest/Echo:1.0";

class DsiEcho : public PortableServer::DynamicImplementation {
 public:
  explicit DsiEcho(CORBA::ORB_ptr orb) : orb_(CORBA::ORB::_duplicate(orb)) {}

  char* _primary_interface(const PortableServer::ObjectId&, PortableServer::POA_ptr) override {
    return CORBA::string_dup(ECHO_ID);
  }

  void invoke(CORBA::ServerRequest_ptr r) override {
    CHECK(std::strcmp(r->operation(), "divide") == 0);
    CORBA::NVList_ptr args = nullptr;
    orb_->create_list(0, args);
    args->add(CORBA::ARG_IN)->value()->replace(CORBA::_tc_long, nullptr);
    args->add(CORBA::ARG_IN)->value()->replace(CORBA::_tc_long, nullptr);
    args->add(CORBA::ARG_OUT)->value()->replace(CORBA::_tc_long, nullptr);
    r->arguments(args);
    CORBA::Long a = 0, b = 0;
    CHECK(*args->item(0)->value() >>= a);
    CHECK(*args->item(1)->value() >>= b);
    *args->item(2)->value() <<= static_cast<CORBA::Long>(a % b);
    CORBA::Any result;
    result <<= static_cast<CORBA::Long>(a / b);
    r->set_result(result);
  }

 private:
  CORBA::ORB_var orb_;
};

CORBA::ORB_ptr init(const char* id, std::vector<std::string> args) {
  args.insert(args.begin(), id);
  std::vector<char*> argv;
  for (auto& a : args) argv.push_back(&a[0]);
  argv.push_back(nullptr);
  int argc = static_cast<int>(args.size());
  return CORBA::ORB_init(argc, argv.data(), id);
}

// A reference to a DSI Echo of orb, through its IOR.
CORBA::Object_ptr serve(CORBA::ORB_ptr orb, CORBA::ORB_ptr client) {
  CORBA::Object_var o = orb->resolve_initial_references("RootPOA");
  PortableServer::POA_var poa = PortableServer::POA::_narrow(o);
  PortableServer::POAManager_var mgr = poa->the_POAManager();
  mgr->activate();
  PortableServer::Servant_var<DsiEcho> dsi = new DsiEcho(orb);
  PortableServer::ObjectId_var oid = poa->activate_object(dsi);
  CORBA::Object_var ref = poa->id_to_reference(oid.in());
  CORBA::String_var ior = orb->object_to_string(ref);
  return client->string_to_object(ior);
}

}  // namespace

int main() {
  const char* url = std::getenv("RUSTORB_TEST_IFR");
  if (!url) {
    std::cerr << "RUSTORB_TEST_IFR is not set (run through tests/with_ifr.py)" << std::endl;
    return 1;
  }
  std::string ifr = std::string("InterfaceRepository=") + url;
  // The classic mapping has one ORB per process: client and server.
  CORBA::ORB_var client =
      init("ifr", {"-ORBendPoint", "giop:tcp:127.0.0.1:", "-ORBInitRef", ifr});
  CORBA::Object_var echo_ifr = serve(client, client);

  // The repository through the stubs.
  CORBA::Object_var o = client->resolve_initial_references("InterfaceRepository");
  CORBA::Repository_var repo = CORBA::Repository::_narrow(o);
  CHECK(!CORBA::is_nil(repo));
  CHECK(repo->def_kind() == CORBA::dk_Repository);
  CORBA::Contained_var c = repo->lookup_id(ECHO_ID);
  CORBA::InterfaceDef_var echo_def = CORBA::InterfaceDef::_narrow(c);
  CHECK(!CORBA::is_nil(echo_def));
  CORBA::String_var name = echo_def->name();
  CHECK(std::strcmp(name, "Echo") == 0);
  CHECK(echo_def->is_a(ECHO_ID));
  CORBA::InterfaceDef::FullInterfaceDescription_var desc = echo_def->describe_interface();
  CHECK(std::strcmp(desc->id, ECHO_ID) == 0);
  bool found = false;
  for (CORBA::ULong i = 0; i < desc->operations.length(); ++i) {
    const CORBA::OperationDescription& op = desc->operations[i];
    if (std::strcmp(op.name, "divide") != 0) continue;
    found = true;
    CHECK(op.parameters.length() == 3);
    CHECK(std::strcmp(op.parameters[2].name, "remainder") == 0);
    CHECK(op.parameters[2].mode == CORBA::PARAM_OUT);
    CHECK(op.exceptions.length() == 1);
    CHECK(op.result->kind() == CORBA::tk_long);
  }
  CHECK(found);
  CORBA::Contained_var none = repo->lookup_id("IDL:no/such:1.0");
  CHECK(CORBA::is_nil(none));

  CORBA::Contained_var pc = repo->lookup("InteropTest::Point");
  CORBA::StructDef_var point = CORBA::StructDef::_narrow(pc);
  CHECK(!CORBA::is_nil(point));
  CORBA::StructMemberSeq_var members = point->members();
  CHECK(members->length() == 2);
  CHECK(std::strcmp(members[0].name, "x") == 0);
  CHECK(members[0].type->kind() == CORBA::tk_double);
  CHECK(!CORBA::is_nil(members[0].type_def));

  try {
    echo_def->destroy();
    CHECK(false);
  } catch (const CORBA::NO_IMPLEMENT&) {
  }

  // _get_interface of a server with an IFR, and of one without.
  CORBA::InterfaceDef_var via = echo_ifr->_get_interface();
  CHECK(!CORBA::is_nil(via));
  CORBA::String_var via_id = via->id();
  CHECK(std::strcmp(via_id, ECHO_ID) == 0);
  CHECK(via->_is_equivalent(echo_def));
  // The daemon has no repository of its own to look its Repository up in.
  try {
    CORBA::InterfaceDef_var x = repo->_get_interface();
    CHECK(false);
  } catch (const CORBA::INTF_REPOS& e) {
    CHECK(e.minor() == 0x4f4d0001u);
  }
  try {
    CORBA::InterfaceDef_var x = client->_get_interface();
    CHECK(false);
  } catch (const CORBA::NO_IMPLEMENT&) {
  }

  // create_operation_list, then a DII call with it.
  CORBA::Contained_var dc = via->lookup("divide");
  CORBA::OperationDef_var divide = CORBA::OperationDef::_narrow(dc);
  CHECK(!CORBA::is_nil(divide));
  CORBA::NVList_var list;
  client->create_operation_list(divide, list.out());
  CHECK(list->count() == 3);
  CHECK(std::strcmp(list->item(0)->name(), "a") == 0);
  CHECK(list->item(0)->flags() == CORBA::ARG_IN);
  CHECK(std::strcmp(list->item(2)->name(), "remainder") == 0);
  CHECK(list->item(2)->flags() == CORBA::ARG_OUT);
  CORBA::TypeCode_var t = list->item(2)->value()->type();
  CHECK(t->kind() == CORBA::tk_long);
  *list->item(0)->value() <<= static_cast<CORBA::Long>(17);
  *list->item(1)->value() <<= static_cast<CORBA::Long>(5);
  CORBA::NamedValue_var result;
  client->create_named_value(result.out());
  CORBA::TypeCode_var rt = divide->result();
  result->value()->replace(rt, nullptr);
  CORBA::Request_var req;
  echo_ifr->_create_request(CORBA::Context::_nil(), "divide", list, result, req.out(), 0);
  req->invoke();
  CORBA::Long quotient = 0, remainder = 0;
  CHECK(req->return_value() >>= quotient);
  CHECK(*list->item(2)->value() >>= remainder);
  CHECK(quotient == 3);
  CHECK(remainder == 2);
  try {
    CORBA::NVList_var l2;
    client->create_operation_list(CORBA::OperationDef::_nil(), l2.out());
    CHECK(false);
  } catch (const CORBA::BAD_PARAM&) {
  }

  client->destroy();
  std::cout << "classic ifr: ok" << std::endl;
  return 0;
}
