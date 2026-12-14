// The JacORB probe of run-ifr-probe.sh: reads an Interface Repository
// through the CORBA IFR interfaces of the standard Java mapping (JacORB's
// org.omg.CORBA classes) and calls _get_interface_def() on Echo servers. It
// prints the same lines as impls/omniorbpy/ifr_probe.py (see there for the
// format).
//
//   ifr-probe [--dump] [--naming CORBALOC] [OBJECT ...] [ORB options]

package interop;

import java.math.BigDecimal;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

import org.omg.CORBA.AliasDef;
import org.omg.CORBA.AliasDefHelper;
import org.omg.CORBA.Any;
import org.omg.CORBA.AttributeDef;
import org.omg.CORBA.AttributeDefHelper;
import org.omg.CORBA.AttributeMode;
import org.omg.CORBA.ConstantDef;
import org.omg.CORBA.ConstantDefHelper;
import org.omg.CORBA.Contained;
import org.omg.CORBA.Container;
import org.omg.CORBA.ContainerHelper;
import org.omg.CORBA.DefinitionKind;
import org.omg.CORBA.EnumDefHelper;
import org.omg.CORBA.ExceptionDefHelper;
import org.omg.CORBA.IDLType;
import org.omg.CORBA.Initializer;
import org.omg.CORBA.InterfaceDef;
import org.omg.CORBA.InterfaceDefHelper;
import org.omg.CORBA.InterfaceDefPackage.FullInterfaceDescription;
import org.omg.CORBA.ORB;
import org.omg.CORBA.OperationDef;
import org.omg.CORBA.OperationDefHelper;
import org.omg.CORBA.OperationMode;
import org.omg.CORBA.ParameterDescription;
import org.omg.CORBA.ParameterMode;
import org.omg.CORBA.PrimitiveKind;
import org.omg.CORBA.Repository;
import org.omg.CORBA.RepositoryHelper;
import org.omg.CORBA.StructDefHelper;
import org.omg.CORBA.StructMember;
import org.omg.CORBA.SystemException;
import org.omg.CORBA.TCKind;
import org.omg.CORBA.TypeCode;
import org.omg.CORBA.UnionDef;
import org.omg.CORBA.UnionDefHelper;
import org.omg.CORBA.UnionMember;
import org.omg.CORBA.UserException;
import org.omg.CORBA.ValueBoxDefHelper;
import org.omg.CORBA.ValueDef;
import org.omg.CORBA.ValueDefHelper;
import org.omg.CORBA.ValueMemberDef;
import org.omg.CORBA.ValueMemberDefHelper;
import org.omg.CORBA.portable.InputStream;
import org.omg.CosNaming.NamingContextExt;
import org.omg.CosNaming.NamingContextExtHelper;

public final class IfrProbe {

    private static final String[] TK_NAMES = {
        "null", "void", "short", "long", "ushort", "ulong", "float", "double",
        "boolean", "char", "octet", "any", "TypeCode", "Principal", "objref",
        "struct", "union", "enum", "string", "sequence", "array", "alias",
        "except", "longlong", "ulonglong", "longdouble", "wchar", "wstring",
        "fixed", "value", "value_box", "native", "abstract_interface",
        "local_interface",
    };

    // The DefinitionKind enumerators without their "dk_" prefix, in order.
    private static final String[] DK_NAMES = {
        "none", "all", "Attribute", "Constant", "Exception", "Interface",
        "Module", "Operation", "Typedef", "Alias", "Struct", "Union", "Enum",
        "Primitive", "String", "Sequence", "Array", "Repository", "Wstring",
        "Fixed", "Value", "ValueBox", "ValueMember", "Native",
        "AbstractInterface", "LocalInterface",
    };

    private interface Call {
        String get() throws Exception;
    }

    private interface Items<T> {
        T[] get();
    }

    private static String kindName(TypeCode tc) {
        return TK_NAMES[tc.kind().value()];
    }

    private static boolean named(String k) {
        return k.equals("objref") || k.equals("struct") || k.equals("union") || k.equals("enum")
            || k.equals("alias") || k.equals("except") || k.equals("value") || k.equals("value_box")
            || k.equals("native") || k.equals("abstract_interface") || k.equals("local_interface");
    }

    private static String tcStr(TypeCode tc) throws Exception {
        String k = kindName(tc);
        if (named(k)) return k + ":" + tc.id();
        if (k.equals("string") || k.equals("wstring"))
            return tc.length() != 0 ? k + "<" + tc.length() + ">" : k;
        if (k.equals("sequence")) {
            String inner = tcStr(tc.content_type());
            return tc.length() != 0 ? "sequence<" + inner + "," + tc.length() + ">" : "sequence<" + inner + ">";
        }
        if (k.equals("array")) return "array<" + tcStr(tc.content_type()) + "," + tc.length() + ">";
        if (k.equals("fixed")) return "fixed<" + tc.fixed_digits() + "," + tc.fixed_scale() + ">";
        return k;
    }

    private static TypeCode unalias(TypeCode tc) throws Exception {
        while (tc.kind() == TCKind.tk_alias) tc = tc.content_type();
        return tc;
    }

    // An any's value, as value_str in ifr_probe.py prints it.
    private static String valueStr(Any a) throws Exception {
        TypeCode tc = unalias(a.type());
        if (tc.kind() == TCKind.tk_fixed) {
            BigDecimal f = a.extract_fixed();
            return f.setScale(Math.max(f.scale(), tc.fixed_scale())).toPlainString();
        }
        // JacORB reads wide characters from an any's stream only with a
        // negotiated code set, which that stream does not have.
        if (tc.kind() == TCKind.tk_wchar) return String.valueOf(a.extract_wchar());
        if (tc.kind() == TCKind.tk_wstring) return a.extract_wstring();
        InputStream in = a.create_input_stream();
        switch (tc.kind().value()) {
            case TCKind._tk_boolean: return in.read_boolean() ? "TRUE" : "FALSE";
            case TCKind._tk_char: return String.valueOf(in.read_char());
            case TCKind._tk_octet: return Integer.toString(in.read_octet() & 0xff);
            case TCKind._tk_short: return Short.toString(in.read_short());
            case TCKind._tk_ushort: return Integer.toString(in.read_ushort() & 0xffff);
            case TCKind._tk_long: return Integer.toString(in.read_long());
            case TCKind._tk_ulong: return Integer.toUnsignedString(in.read_ulong());
            case TCKind._tk_longlong: return Long.toString(in.read_longlong());
            case TCKind._tk_ulonglong: return Long.toUnsignedString(in.read_ulonglong());
            case TCKind._tk_float: return Double.toString(in.read_float());
            case TCKind._tk_double: return Double.toString(in.read_double());
            case TCKind._tk_string: return in.read_string();
            case TCKind._tk_enum: return tc.member_name(in.read_ulong());
            default: return "?" + kindName(tc);
        }
    }

    private static String exc(SystemException e) {
        return e.getClass().getSimpleName() + String.format(" minor 0x%08x", e.minor);
    }

    private static void out(int depth, String text) {
        StringBuilder b = new StringBuilder();
        for (int i = 0; i < depth; i++) b.append("  ");
        System.out.println(b.append(text));
    }

    private static void line(int depth, String label, Call f) throws Exception {
        String text;
        try {
            text = f.get();
        } catch (SystemException e) {
            text = "!" + exc(e);
        }
        out(depth, label + " " + text);
    }

    // f()'s array, or nothing after printing the exception it raised.
    private static <T> List<T> items(int depth, String label, Items<T> f) {
        List<T> list = new ArrayList<>();
        try {
            Collections.addAll(list, f.get());
        } catch (SystemException e) {
            out(depth, label + " !" + exc(e));
        }
        return list;
    }

    private static String ids(Contained[] seq) {
        StringBuilder b = new StringBuilder();
        for (Contained c : seq) b.append(b.length() == 0 ? "" : " ").append(c.id());
        return b.length() == 0 ? "-" : b.toString();
    }

    private static String typeOf(IDLType t) throws Exception {
        return tcStr(t.type());
    }

    private static boolean isContainer(String k) {
        return k.equals("Module") || k.equals("Struct") || k.equals("Union") || k.equals("Exception")
            || k.equals("Interface") || k.equals("AbstractInterface") || k.equals("LocalInterface")
            || k.equals("Value");
    }

    private static void dump(Container container, int depth) throws Exception {
        for (Contained c : container.contents(DefinitionKind.dk_all, true)) {
            String kind;
            try {
                kind = DK_NAMES[c.def_kind().value()];
            } catch (SystemException e) {
                out(depth, "? " + c.absolute_name() + " " + c.id() + " def_kind " + exc(e));
                continue;
            }
            out(depth, kind + " " + c.absolute_name() + " " + c.id() + " " + c.version());
            int sub = depth + 2;
            switch (kind) {
                case "Constant": {
                    ConstantDef d = ConstantDefHelper.narrow(c);
                    line(sub, "type", () -> tcStr(d.type()));
                    line(sub, "value", () -> valueStr(d.value()));
                    break;
                }
                case "Struct":
                case "Exception": {
                    List<StructMember> ms = items(sub, "members", () -> kind.equals("Struct")
                        ? StructDefHelper.narrow(c).members() : ExceptionDefHelper.narrow(c).members());
                    for (StructMember m : ms) out(sub, "member " + m.name + " " + tcStr(m.type));
                    break;
                }
                case "Union": {
                    UnionDef d = UnionDefHelper.narrow(c);
                    line(sub, "discriminator", () -> tcStr(d.discriminator_type()));
                    for (UnionMember m : items(sub, "members", d::members)) {
                        String label = m.label.type().kind() == TCKind.tk_octet ? "default" : valueStr(m.label);
                        out(sub, "case " + label + " " + m.name + " " + tcStr(m.type));
                    }
                    break;
                }
                case "Enum":
                    line(sub, "members", () -> String.join(" ", EnumDefHelper.narrow(c).members()));
                    break;
                case "Alias":
                    line(sub, "original", () -> typeOf(AliasDefHelper.narrow(c).original_type_def()));
                    break;
                case "ValueBox":
                    line(sub, "original", () -> typeOf(ValueBoxDefHelper.narrow(c).original_type_def()));
                    break;
                case "Interface":
                case "AbstractInterface":
                case "LocalInterface":
                    line(sub, "bases", () -> ids(InterfaceDefHelper.narrow(c).base_interfaces()));
                    break;
                case "Operation": {
                    OperationDef d = OperationDefHelper.narrow(c);
                    line(sub, "result", () -> tcStr(d.result()));
                    line(sub, "mode", () -> d.mode().value() == OperationMode._OP_ONEWAY ? "OP_ONEWAY" : "OP_NORMAL");
                    for (ParameterDescription p : items(sub, "params", d::params)) {
                        int m = p.mode.value();
                        String mode = m == ParameterMode._PARAM_IN ? "in" : m == ParameterMode._PARAM_OUT ? "out" : "inout";
                        out(sub, "param " + mode + " " + p.name + " " + tcStr(p.type));
                    }
                    line(sub, "raises", () -> ids(d.exceptions()));
                    line(sub, "contexts", () -> d.contexts().length == 0 ? "-" : String.join(" ", d.contexts()));
                    break;
                }
                case "Attribute": {
                    AttributeDef d = AttributeDefHelper.narrow(c);
                    line(sub, "type", () -> tcStr(d.type()));
                    line(sub, "mode", () -> d.mode().value() == AttributeMode._ATTR_READONLY ? "ATTR_READONLY" : "ATTR_NORMAL");
                    break;
                }
                case "ValueMember": {
                    ValueMemberDef d = ValueMemberDefHelper.narrow(c);
                    line(sub, "type", () -> tcStr(d.type()));
                    line(sub, "access", () -> d.access() == org.omg.CORBA.PUBLIC_MEMBER.value ? "public" : "private");
                    break;
                }
                case "Value": {
                    ValueDef d = ValueDefHelper.narrow(c);
                    line(sub, "base", () -> d.base_value() == null ? "-" : d.base_value().id());
                    line(sub, "abstract_bases", () -> ids(d.abstract_base_values()));
                    line(sub, "supported", () -> ids(d.supported_interfaces()));
                    out(sub, "flags abstract=" + (d.is_abstract() ? 1 : 0) + " custom=" + (d.is_custom() ? 1 : 0)
                        + " truncatable=" + (d.is_truncatable() ? 1 : 0));
                    for (Initializer i : items(sub, "initializers", d::initializers)) {
                        List<String> args = new ArrayList<>();
                        for (StructMember m : i.members) args.add(tcStr(m.type) + " " + m.name);
                        out(sub, "factory " + i.name + "(" + String.join(", ", args) + ")");
                    }
                    break;
                }
                default:
                    break;
            }
            if (isContainer(kind)) dump(ContainerHelper.narrow(c), depth + 1);
        }
    }

    private static String outcome(Call f) {
        try {
            return "-> " + f.get();
        } catch (SystemException e) {
            return exc(e);
        } catch (UserException e) {
            return e.getClass().getSimpleName();
        } catch (Exception e) {
            return e.getClass().getSimpleName();
        }
    }

    private static String found(Contained c) {
        return c == null ? "-" : DK_NAMES[c.def_kind().value()] + " " + c.absolute_name();
    }

    private static void repositoryChecks(Repository repo) {
        String echoId = "IDL:rustorb.org/InteropTest/Echo:1.0";
        System.out.println("lookup_id Echo " + outcome(() -> found(repo.lookup_id(echoId))));
        System.out.println("lookup_id unknown " + outcome(() -> found(repo.lookup_id("IDL:no/such:1.0"))));
        System.out.println("lookup ::InteropTest::Point " + outcome(() -> found(repo.lookup("::InteropTest::Point"))));
        System.out.println("lookup InteropTest::Echo::echo_long "
            + outcome(() -> found(repo.lookup("InteropTest::Echo::echo_long"))));
        System.out.println("lookup_name Color " + outcome(() -> {
            List<String> names = new ArrayList<>();
            for (Contained c : repo.lookup_name("Color", -1, DefinitionKind.dk_all, false)) names.add(c.absolute_name());
            Collections.sort(names);
            return String.join(" ", names);
        }));
        System.out.println("get_primitive pk_long " + outcome(() -> typeOf(repo.get_primitive(PrimitiveKind.pk_long))));
        System.out.println("get_canonical_typecode Record " + outcome(() -> {
            TypeCode t = StructDefHelper.narrow(repo.lookup_id("IDL:rustorb.org/InteropTest/Record:1.0")).type();
            TypeCode tc = repo.get_canonical_typecode(t);
            return tcStr(tc) + " members=" + tc.member_count();
        }));
        InterfaceDef echo = InterfaceDefHelper.narrow(repo.lookup_id(echoId));
        System.out.println("is_a Echo " + outcome(() -> echo.is_a(echoId) ? "True" : "False"));
        System.out.println("describe_interface Echo " + outcome(() -> {
            FullInterfaceDescription fid = echo.describe_interface();
            return fid.id + " operations=" + fid.operations.length + " attributes=" + fid.attributes.length
                + " first=" + fid.operations[0].name;
        }));
        System.out.println("describe Echo " + outcome(() -> DK_NAMES[echo.describe().kind.value()]));
        System.out.println("create_struct " + outcome(() -> {
            repo.create_struct("IDL:X:1.0", "X", "1.0", new StructMember[0]);
            return "created";
        }));
        System.out.println("destroy " + outcome(() -> {
            echo.destroy();
            return "None";
        }));
    }

    public static void main(String[] args) throws Exception {
        ORB orb = ORB.init(args, null);
        boolean dump = false;
        String naming = "corbaloc::naming:2809/NameService";
        List<String> objects = new ArrayList<>();
        for (int i = 0; i < args.length; i++) {
            if (args[i].equals("--dump")) dump = true;
            else if (args[i].equals("--naming") && i + 1 < args.length) naming = args[++i];
            else if (args[i].startsWith("-ORB")) i++;  // an ORB option and its value
            else objects.add(args[i]);
        }
        if (dump) {
            Repository repo = RepositoryHelper.narrow(orb.resolve_initial_references("InterfaceRepository"));
            System.out.println("== dump");
            dump(repo, 0);
            System.out.println("== repository");
            repositoryChecks(repo);
        }
        if (!objects.isEmpty()) {
            NamingContextExt nc = NamingContextExtHelper.narrow(orb.string_to_object(naming));
            System.out.println("== get_interface");
            for (String name : objects) {
                org.omg.CORBA.Object target = nc.resolve_str(name);
                System.out.println(name + " " + outcome(() -> {
                    org.omg.CORBA.Object i = target._get_interface_def();
                    return i == null ? "-" : InterfaceDefHelper.narrow(i).id();
                }));
            }
        }
        System.out.flush();
        orb.shutdown(false);
    }
}
