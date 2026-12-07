// Operation tables: an interface's operations as data (names, parameter
// modes, TypeCodes, user exceptions) with the code that reads and writes
// their values and calls them on an implementation. rustorb-idl -bcsharp
// -Wboperations writes one per interface (<Name>Helper.operations()), as
// the Ruby generated code has its Rustorb::Operation tables.
//
// They are for code that carries requests without generated stubs and
// skeletons, such as OpenRTM-aist's service ports on librtmc
// (docs/openrtm-ruby-dotnet.md): the values go through plain CDR bytes
// (Rustorb.Cdr), in the order of a GIOP request and reply body.
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#nullable enable

using System;
using System.Collections.Generic;

namespace Rustorb
{
    /// <summary>A parameter of an operation: its name, mode and TypeCode, and
    /// how its value (boxed) is written and read.</summary>
    public sealed class Parameter
    {
        public Parameter(string name, Corba.ParameterMode mode, Corba.TypeCode type,
                         Action<CdrOutput, object?> write, Func<CdrInput, object?> read)
        {
            Name = name;
            Mode = mode;
            Type = type;
            Write = write;
            Read = read;
        }

        public string Name { get; }
        public Corba.ParameterMode Mode { get; }
        public Corba.TypeCode Type { get; }
        public Action<CdrOutput, object?> Write { get; }
        public Func<CdrInput, object?> Read { get; }
    }

    /// <summary>A user exception an operation may raise: its TypeCode, its
    /// class, and how its members are written and read (in a reply body they
    /// follow its repository id).</summary>
    public sealed class OperationException
    {
        public OperationException(Corba.TypeCode type, Type exceptionType,
                                  Action<CdrOutput, Corba.UserException> write,
                                  Func<CdrInput, Corba.UserException> read)
        {
            Type = type;
            ExceptionType = exceptionType;
            Write = write;
            Read = read;
        }

        public Corba.TypeCode Type { get; }
        public Type ExceptionType { get; }
        public string Id => Type.id();

        /// <summary>Writes the members of the exception.</summary>
        public Action<CdrOutput, Corba.UserException> Write { get; }

        /// <summary>Reads the members of the exception.</summary>
        public Func<CdrInput, Corba.UserException> Read { get; }
    }

    /// <summary>An operation (or attribute accessor, _get_x / _set_x) of an
    /// interface.</summary>
    public sealed class Operation
    {
        public Operation(string name, bool oneway, Corba.TypeCode? result,
                         Action<CdrOutput, object?>? writeResult, Func<CdrInput, object?>? readResult,
                         Parameter[] parameters, OperationException[] exceptions,
                         Action<object, CdrInput, CdrOutput> invoke)
        {
            Name = name;
            Oneway = oneway;
            Result = result;
            WriteResult = writeResult;
            ReadResult = readResult;
            Parameters = Array.AsReadOnly(parameters);
            Exceptions = Array.AsReadOnly(exceptions);
            Invoke = invoke;
        }

        /// <summary>The name on the wire.</summary>
        public string Name { get; }
        public bool Oneway { get; }

        /// <summary>The TypeCode of the result; null for void.</summary>
        public Corba.TypeCode? Result { get; }
        public Action<CdrOutput, object?>? WriteResult { get; }
        public Func<CdrInput, object?>? ReadResult { get; }
        public IReadOnlyList<Parameter> Parameters { get; }
        public IReadOnlyList<OperationException> Exceptions { get; }

        /// <summary>Calls the operation on an implementation (of the
        /// interface's I&lt;Name&gt;Operations): reads the in and inout values
        /// from the input as a request body has them, and writes the result
        /// and the inout and out values to the output as a reply body has
        /// them. A user exception of the operation is thrown, as the
        /// implementation threw it.</summary>
        public Action<object, CdrInput, CdrOutput> Invoke { get; }

        /// <summary>The user exception of this operation that e is, or
        /// null.</summary>
        public OperationException? FindException(Exception e)
        {
            foreach (OperationException x in Exceptions)
            {
                if (x.ExceptionType.IsInstanceOfType(e))
                {
                    return x;
                }
            }
            return null;
        }

        /// <summary>The user exception of this operation with the repository
        /// id, or null.</summary>
        public OperationException? FindException(string id)
        {
            foreach (OperationException x in Exceptions)
            {
                if (x.Id == id)
                {
                    return x;
                }
            }
            return null;
        }
    }
}
