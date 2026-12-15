# DII と DSI

[#44](https://github.com/rustorb/rustorb/issues/44)。生成コードなしで要求を組み立てて送る DII（Dynamic Invocation Interface）と、生成コードなしで要求を受ける DSI（Dynamic Skeleton Interface）を、Rust のコア（`rustorb-core`）と Python のバインディングに加えた。C ABI（`rustorb-ffi`）と C++ は [#155](https://github.com/rustorb/rustorb/issues/155)、Java は [#156](https://github.com/rustorb/rustorb/issues/156)、従来型の C++ マッピング（`cpp/classic`）は [#287](https://github.com/rustorb/rustorb/issues/287) で加えた。

値はすべて Any で受け渡す。valuetype の共有とキャッシュの扱いは静的なスタブ・スケルトンと同じ（C++ と Java は Any が値を参照で持つことで保つ。[valuetype.md](valuetype.md#any-の中のインスタンス)、[#164](https://github.com/rustorb/rustorb/issues/164)）。

## コア（`rustorb_core::dii`）

### DII

`ObjectRef::create_request(op)` が `DiiRequest` を返す。

- 引数：`add_in_arg(name, any)`・`add_inout_arg(name, any)`・`add_out_arg(name, tc)`。`arguments_mut()` で `NamedValue`（名前・値・`ArgMode`）の列を直接いじってもよい。`out` の値は応答が来るまで `Value::Void`
- `set_return_type(tc)`（既定は `void`）、`add_exception(tc)`（受け取るユーザー例外の TypeCode）、`set_timeout`
- 送り方：`invoke`（同期）、`invoke_async`（`Send` な `Future`、[async-api.md](async-api.md)）、`send_oneway`、`send_deferred` の後に `poll_response` / `get_response`。deferred の要求は ORB のランタイムで送り、応答はチャネルで受ける
- 応答の後は `result()` が戻り値、`arguments()` の `inout` と `out` が応答の値
- ユーザー例外は `Exception::User` で返る。`exception_value(&e)` が例外リストの TypeCode でその本体を Any にする。リストにない例外は `UNKNOWN`（completed yes）

### DSI

`DynamicImplementation`（`primary_interface`・`is_a`・`invoke`）を実装し、`DynamicServant(impl)` を POA に登録する。`invoke` が受け取る `ServerRequest` は次の順に使う。

1. `arguments(params)`：パラメーターの名前・TypeCode・向きの列を渡すと、`in` と `inout` の値を読んで返す。1回だけ呼べる（2回目は `BAD_INV_ORDER`）
2. `parameters_mut()` で `out` と `inout` の値を書く
3. `set_result(any)` か `set_exception(any)`。`set_exception` は `tk_except` の Any でなければ `BAD_PARAM`。`arguments` より前の `set_result` は `BAD_INV_ORDER`

`invoke` が返ると、ORB が結果か例外を応答に書く。`invoke` が `Err` を返せばそのシステム例外が応答になる。

`ServerRequest` は要求の本体を所有する（`DetachedInput`：本体のバッファの共有と読み始めの位置）ので、`invoke` の外に持ち出す実装（Python のバインディング）でも本体を写さない。

## Python（`rustorb.CORBA`・`rustorb.PortableServer`）

標準の Python マッピングの API。

- `obj._request(op)` と `obj._create_request(ctx, op, arg_list, result, exceptions)`、`orb.create_list` / `create_named_value` / `create_exception_list`
- `Request`：`add_in_arg` / `add_inout_arg` / `add_out_arg`、`set_return_type`、`add_exception`、`invoke`・`send_oneway`・`send_deferred`・`poll_response`・`get_response`、`return_value()`、`arguments()`（`NVList`）
- `orb.send_multiple_requests_oneway` / `_deferred`、`poll_next_response`、`get_next_response`
- `PortableServer.DynamicImplementation` を継承して `invoke(request)` と `_primary_interface(oid, poa)` を書く。`ServerRequest` は `operation()`・`arguments(nvlist)`・`set_result`・`set_exception`

決めたこと：

- Python の値と Any の変換と呼び出しは1つの valuetype のスコープの中で行う。引数と戻り値の間で共有した valuetype は共有のまま届く。`send_deferred` はスコープの外で送るので、送るまで値を保つ
- 応答の値は `invoke` の後で Python の値に戻す。`in` の引数は送ったときのものをそのまま使い、もう一度は変換しない
- サーバントがリストにないユーザー例外を投げたときは、クライアントで `UNKNOWN`（minor `UNLISTED_USER_EXCEPTION`）にする
- POA に登録するときのリポジトリ ID は `_primary_interface(None, None)` から取る
- `get_next_response` は deferred の要求を1ミリ秒ごとに見て回る（応答の届いた順の通知は持たない）
- コンテキスト（`ctx`・`ctxlist`）は扱わない。`ServerRequest.ctx()` は `NO_IMPLEMENT`。`orb.create_operation_list` は Interface Repository の `OperationDef` から `NVList` を作る（[interface-repository.md](interface-repository.md)）

## C ABI（`rustorb.h`）

[#155](https://github.com/rustorb/rustorb/issues/155)。コアの `DiiRequest` と `ServerRequest` をそのままハンドルにした。値はすべて `rorb_any`、向きは `RORB_ARG_IN`・`RORB_ARG_OUT`・`RORB_ARG_INOUT`（1・2・3、CORBA の `ARG_*` と同じ値）。

DII：

- `rorb_request_new(target, op, len, &req, exc)` / `rorb_request_release`
- `rorb_request_add_arg(req, name, len, flags, any, exc)`：`out` は Any の TypeCode だけを使う。`rorb_any_typed(tc)` が値のない、型だけの Any を作る
- `rorb_request_set_return_type`、`rorb_request_add_exception`、`rorb_request_set_timeout`（マイクロ秒。負ならポリシーどおり、0 なら無制限）
- `rorb_request_invoke`・`rorb_request_send_oneway`・`rorb_request_send_deferred`・`rorb_request_poll_response(req, &ready, exc)`・`rorb_request_get_response`
- 応答の後：`rorb_request_result`、`rorb_request_argument(req, i, &any, exc)`（`inout` と `out` は応答の値）。ユーザー例外のときは送る関数が `RORB_USER_EXCEPTION` を返し、`rorb_request_exception` が例外リストの TypeCode で読んだ本体の Any を返す。リストにない例外は `UNKNOWN`（minor `UNLISTED_USER_EXCEPTION`、completed yes）のシステム例外になる
- oneway は他の呼び出しと同じく SyncScope のポリシーに従う（[sync-scope.md](sync-scope.md)）

DSI：DSI のサーバントは、他のサーバントと同じ vtable のサーバント。`dispatch` の中で次の順に呼ぶ。

1. `rorb_server_request_new(in, op, len, &sr, exc)`：受けた本体（`rorb_in`）から `ServerRequest` を作る。本体を読む前に呼ぶ
2. `rorb_server_request_add_param(sr, name, len, flags, tc, exc)` をパラメーターの数だけ呼び、`rorb_server_request_arguments` で `in` と `inout` を読む（2回目は `BAD_INV_ORDER`）。`rorb_server_request_argument(sr, i, &any, exc)` が読んだ値
3. `rorb_server_request_set_argument(sr, i, any, exc)` で `out` と `inout` を書く（`in` のパラメーターや型の違う Any は `BAD_PARAM`）
4. `rorb_server_request_set_result` か `rorb_server_request_set_exception`
5. `rorb_server_request_reply(sr, reply, exc)` が結果か例外を `dispatch` の `rorb_server_reply` に書く

PI の `arguments`・`result`・`exceptions` は、コアと同じく DII と DSI の要求で使える（[portable-interceptors.md](portable-interceptors.md)）。

## C++（`<rustorb/dii.h>`、`<rustorb/cdr.h>` が読み込む）

IDL to C++11 マッピングの DII / DSI。

- `obj->_request(op)` と `obj->_create_request(ctx, op, arg_list, result, [exclist, ctxlist,] request, flags)`、`orb->create_list` / `create_named_value` / `create_exception_list`
- `CORBA::Request`：`add_in_arg(name)` / `add_inout_arg` / `add_out_arg` が `Any&` を返す。`out` には型だけを入れる（`rustorb::detail::typed_any(tc)` か、その型の値）。`set_return_type`、`exceptions()->add(tc)`、`invoke`・`send_oneway`・`send_deferred`・`poll_response`・`get_response`、`return_value()`、`arguments()`（`NVList`）、`target()`・`operation()`・`result()`・`exceptions()`
- `NVList`（`add`・`add_item`・`add_value`・`item`・`remove`・`count`、範囲外は `CORBA::Bounds`）、`NamedValue`、`ExceptionList`
- `orb->send_multiple_requests_oneway` / `_deferred`、`poll_next_response`、`get_next_response`
- `PortableServer::DynamicImplementation` を継承して `invoke(object_reference<ServerRequest>)` と `_primary_interface(oid, poa)` を書く。`ServerRequest` は `operation()`・`arguments(nvlist)`・`set_result`・`set_exception`

決めたこと：

- ユーザー例外は `CORBA::UnknownUserException` で返る。`exception()` が例外リストの TypeCode で読んだ本体の Any（標準の C++ マッピングと同じ）。サーバントの `invoke` が `UnknownUserException` を投げたときは、その Any を `set_exception` したのと同じに扱う
- リストにないユーザー例外は `CORBA::UNKNOWN`（minor `0x4f4d0001`、completed yes）。Python と同じ
- `Request` は送るたびに、そのときの引数・戻り値の型・例外リストから C ABI の要求を作る。同じ `Request` を何度も送れる
- ローカルなオブジェクト（`LocalObject`）への `_request` は `NO_IMPLEMENT`
- `ServerRequest::arguments` は `NVList` の Any の TypeCode をパラメーターの型にする。読んだ値を同じ `NVList` に入れ、`invoke` から戻るときに `out` と `inout` の値を応答に書く
- POA に登録するときのリポジトリ ID は `_primary_interface({}, nullptr)` から1回だけ取る
- `get_next_response` は ORB ごとの deferred の要求を1ミリ秒ごとに見て回る。何もないときは `BAD_INV_ORDER`
- コンテキスト（`ctx`・`ctxlist`・`Request::ctx()`・`ServerRequest::ctx()`）と `get_default_context` は `NO_IMPLEMENT`
- valuetype：Any は値を参照で持つ（[valuetype.md](valuetype.md#any-の中のインスタンス)）。同じインスタンスを2つの引数の Any に入れると1つの値として送られ、DSI のサーバントが2つの引数から取り出すと同じインスタンスになる（[#164](https://github.com/rustorb/rustorb/issues/164)）

## 従来型の C++（`<rustorb/classic/CORBA.h>`、`detail/dii.h`）

OpenRTM-aist が使う従来型の C++ マッピング（[openrtm-cpp.md](openrtm-cpp.md)）の DII / DSI。OpenRTM-aist の上の ORB に依存しない C API（[openrtm-ruby-dotnet.md](openrtm-ruby-dotnet.md)）のサービスポートが使う。API は C++ マッピング 1.3 のとおりで、ポインター（`_ptr`）と `_var` で持つ。

- `obj->_request(op)`（`Request_ptr`）と `obj->_create_request(ctx, op, arg_list, result, [exclist, ctxlist,] request.out(), flags)`、`orb->create_list(n, list.out())` / `create_named_value` / `create_exception_list` / `create_environment`
- `CORBA::Request`：`add_in_arg([name])` / `add_inout_arg` / `add_out_arg` が `Any&` を返す。`out` には型だけを入れる（`any.replace(tc, 0)` か、その型の値）。`set_return_type`、`exceptions()->add(tc)`、`invoke`・`send_oneway`・`send_deferred`・`poll_response`・`get_response`、`return_value()`、`env()`、`arguments()`・`result()`・`target()`・`operation()`
- `NVList`（`add`・`add_item`・`add_value`・`add_item_consume`・`add_value_consume`・`item`・`remove`・`count`、範囲外は `CORBA::Bounds`）、`NamedValue`（`name()`・`value()`・`flags()`）、`ExceptionList`（`add`・`add_consume`・`item`・`remove`・`count`）、`Environment`
- `orb->send_multiple_requests_oneway` / `_deferred`（`CORBA::ORB::RequestSeq`）、`poll_next_response`、`get_next_response(req.out())`
- `PortableServer::DynamicImplementation` を継承して `invoke(CORBA::ServerRequest_ptr)` と `char* _primary_interface(oid, poa)` を書く。`ServerRequest` は `operation()`・`arguments(nvlist)`・`set_result`・`set_exception`
- 型だけの Any：`CORBA::Any(tc, 0)` と `any.replace(tc, 0)`（1.1 の型安全でない形。値のポインターを渡すのは `NO_IMPLEMENT`）
- システム例外を Any に入れる `operator<<=(Any&, const SystemException&)`

決めたこと：

- 呼び出しの例外は投げずに `req->env()->exception()` に入れる（マッピングのとおり）。ユーザー例外は例外リストの TypeCode で読んだ本体の Any を持つ `CORBA::UnknownUserException`、リストにないものは `UNKNOWN`（minor `0x4f4d0001`）、システム例外はその型の例外。順番の誤り（`send_deferred` の前の `get_response` など）だけは `BAD_INV_ORDER` を投げる。Java と同じ
- 所有はマッピングのとおり：`NVList::add` などが返す `NamedValue_ptr`、`ExceptionList::item` の TypeCode、`Request` のアクセサーが返すものはリストや要求が持つ（解放しない）。`_create_request` に渡したリストと `NamedValue` は要求が参照を足して持つ。`ServerRequest::arguments` は渡された `NVList` を引き取る
- `ServerRequest::set_exception` にはユーザー例外の Any のほか、システム例外の Any（`any <<= CORBA::NO_RESOURCES(...)`）も渡せる。そのときの返事はそのシステム例外。`invoke` から `CORBA::UnknownUserException` を投げると、その Any を `set_exception` したのと同じ。システム例外を投げるとそれが返事
- `_primary_interface` は1回だけ空の id と nil の POA で呼び、リポジトリ ID にする。`_is_a` はその ID に答える（基底のインターフェースは `_is_a` を上書きして足す）
- それ以外は IDL to C++11 版と同じ：送るたびに C ABI の要求を作る（同じ `Request` を何度も送れる）、ローカルなオブジェクトへの `_request` は `NO_IMPLEMENT`、`get_next_response` は1ミリ秒ごとに見て回る、コンテキストは `NO_IMPLEMENT`
- 従来型のマッピングには valuetype がまだないので、その扱いはない

## Java（`org.omg.CORBA`・`org.omg.PortableServer`）

[#156](https://github.com/rustorb/rustorb/issues/156)。IDL to Java マッピングの DII / DSI を、C ABI の `rorb_request_*` と `rorb_server_request_*` の上に FFM で載せた。クラスとメソッドは標準の javadoc のとおりで、ランタイム（`java/`）が持つ。

- `obj._request(op)` と `obj._create_request(ctx, op, arg_list, result)`・`(ctx, op, arg_list, result, exclist, ctxlist)`、`orb.create_list` / `create_named_value` / `create_exception_list` / `create_context_list` / `create_environment`
- `org.omg.CORBA.Request`：`add_in_arg` / `add_named_in_arg` / `add_inout_arg` / `add_out_arg` などが `Any` を返す。`out` には型だけを入れる（`any.type(tc)`）。`set_return_type`、`exceptions().add(tc)`、`invoke`・`send_oneway`・`send_deferred`・`poll_response`・`get_response`、`return_value()`、`arguments()`（`NVList`）、`env()`、`target()`・`operation()`・`result()`・`contexts()`
- `NVList`（`add`・`add_item`・`add_value`・`item`・`remove`・`count`、範囲外は `org.omg.CORBA.Bounds`）、`NamedValue`、`ExceptionList`、`ContextList`、`Environment`、`ARG_IN`・`ARG_OUT`・`ARG_INOUT`、`UnknownUserException`、`WrongTransaction`
- `orb.send_multiple_requests_oneway` / `_deferred`、`poll_next_response`、`get_next_response`
- `org.omg.PortableServer.DynamicImplementation` を継承して `invoke(ServerRequest)` と `_all_interfaces(poa, oid)` を書く。`ServerRequest` は `operation()`・`arguments(nvlist)`・`set_result`・`set_exception`（古い名前の `op_name`・`params`・`result`・`except` も）

決めたこと：

- 呼び出しの例外は投げずに `env()` に入れる（javadoc の「例外の情報は Request の Environment に入る」。JacORB 3.9 も、動かして確かめたところシステム例外を投げずに `env()` に入れる）。ユーザー例外は `UnknownUserException`（`except` が例外リストの TypeCode で読んだ本体の Any）。リストにないユーザー例外は `UNKNOWN`（minor `0x4f4d0001`、completed yes）。呼び出しの順の誤り（送っていない要求の `poll_response` / `get_response`、応答を待っている要求の `send_deferred`）の `BAD_INV_ORDER` は投げる
- `Request` は送るたびに、そのときの引数・戻り値の型・例外リストから C ABI の要求を作る。同じ `Request` を何度も送れる。`arguments()` の Any は送った後に応答の値に置き換わる（同じ `Any` のオブジェクトのまま）
- `get_next_response` は ORB ごとの deferred の要求を1ミリ秒ごとに見て回る。何もないときは `BAD_INV_ORDER`
- `ServerRequest.arguments` は `NVList` の Any の TypeCode をパラメーターの型にし、読んだ値を同じ Any に入れる。`invoke` から戻るときに `out` と `inout` の Any の値を応答に書く。値を入れていない `out` は `BAD_PARAM` の応答になる
- DSI のサーバントの `invoke` が投げた `SystemException` はそのまま応答になる（完了状態も例外のもの）。その他の例外は `UNKNOWN`（minor 0、COMPLETED_MAYBE）
- POA に登録するときのリポジトリ ID は `_all_interfaces(null, null)` の最初のもの（静的なサーバントと同じ）
- ローカルなオブジェクト（`LocalObject`）の `_request` / `_create_request` は `NO_IMPLEMENT`（minor 4）
- コンテキスト（`ctx` が null でない、または空でない `ctxlist` の `_create_request`、`Request.ctx()`、`ServerRequest.ctx()`）と `get_default_context` は `NO_IMPLEMENT`。`create_operation_list` は Interface Repository の `OperationDef` から `NVList` を作る（[interface-repository.md](interface-repository.md)）
- valuetype：C++ と同じく、Any は値を参照で持ち、引数どうしの共有が保たれる（[#164](https://github.com/rustorb/rustorb/issues/164)）

## .NET（`Corba`・`PortableServer`）

[#186](https://github.com/rustorb/rustorb/issues/186)。IDL4 to C# の DII / DSI を C ABI の上に載せた（[csharp-binding.md](csharp-binding.md)）。名前と形は Java と同じで、違いは次のとおり。

- 呼び出しの例外は投げる（C# の他の呼び出しと同じ）。`env.exception` にも入る
- DSI のサーバントは `_primary_interface(oid, poa)` を書く（`_all_interfaces` はその1つを返す）。`invoke` から `UnknownUserException` を投げてもユーザー例外の応答になる
- `Request` を送るたびに C ABI の要求を作る、`out` と `inout` の Any を同じオブジェクトのまま置き換える、`get_next_response` が1ミリ秒ごとに見て回る（空なら `BAD_INV_ORDER`）、値を入れていない `out` は `BAD_PARAM`、は Java と同じ
- valuetype はまだない（#186 の後の段）

## Ruby（`CORBA`・`PortableServer`）

[#188](https://github.com/rustorb/rustorb/issues/188)。`ruby/lib/rustorb/dii.rb` が C ABI の要求（拡張の `Rustorb::Native::Request`・`ServerRequest`）の上に載る（[ruby-binding.md](ruby-binding.md)）。形は Python と同じで、違いは次のとおり。

- `obj._request(op)`、`obj._create_request(ctx, op, arg_list, result, exceptions = [])`、`orb.create_list`。値は `CORBA::Any`、モードは `CORBA::ARG_IN`・`ARG_OUT`・`ARG_INOUT`。`NVList` は Enumerable で、`item(i)` の範囲外は `CORBA::Bounds`
- リストにあるユーザー例外は `invoke`（と `get_response`）から投げる。Ruby のクラスがないユーザー例外は `UNKNOWN`（minor 0x4f4d0001、COMPLETED_YES）
- DSI のサーバントは `PortableServer::DynamicImplementation` を継承して `invoke(request)` と `_primary_interface(oid, poa)` を書く。ORB の `_is_a` には、最初に活性化するときの `_primary_interface(nil, nil)`（クラスに `IDS` があればそれ）で答える。`invoke` が投げたシステム例外はそのまま応答、その他の例外は `UNKNOWN`（COMPLETED_MAYBE）
- `ServerRequest#arguments(nvlist)` のあと、`out` と `inout` の項目の `argument` を新しい Any に置き換え、`set_result` か `set_exception` を呼ぶ。置き換えなかった `out` は応答で `BAD_PARAM`
- コンテキスト（`ctx`）は `NO_IMPLEMENT`。valuetype はまだない

## テスト

- `crates/rustorb-core/tests/dii.rs`：DSI のサーバントと静的なサーバントを、DII（同期・async・deferred・oneway）で TCP 越しと同一 ORB 内で呼ぶ。`ServerRequest` の呼び出し順の検査
- `python/tests/test_dii.py`：Python の DII から静的なサーバントと DSI のサーバントを呼ぶ。戻り値・構造体・`inout` と `out`・ユーザー例外・システム例外・oneway・deferred と `get_next_response`・`ServerRequest` の呼び出し順・並行する要求
- 相互接続：`interop/impls/rustorbpy-dii` は `rustorbpy` のクライアントとサーバーを、スタブの呼び出しを DII に、サーバントを DSI に差し替えて動かす（`dii_adapters.py`）。basic・any・value・abstract で、omniORB C++・omniORBpy・rustorb（Rust・Python）との組が両方向で `rustorbpy` と同じ結果になる（失敗は `long double` と omniORBpy の wchar の既知のものだけ）。CI では basic（GIOP 1.2 / 1.1）・any・value を回す。valuetype の共有はこの value の組で確かめる
- `cpp/tests/test_dii.cc`：basic・any・value の相互接続の項目を、C++ の DII → DSI、DII → 静的なサーバント、静的なスタブ → DSI の3通りで回す。API の項目：アクセサー、`_create_request`、システム例外、deferred と `get_next_response`、`send_multiple_requests_*`、`NVList` と `Bounds`、ローカルなオブジェクト、`ServerRequest` の呼び出し順、SyncScope に従う oneway、インターセプターの `arguments`・`result`・`exceptions`
- 相互接続：`interop/impls/rustorbcpp-dii` は `rustorbcpp` のクライアントとサーバーを、スタブの呼び出しを DII に、サーバントを DSI に差し替えて動かす（`dii_adapters.h`、環境変数 `RUSTORB_DII=1`）。basic（GIOP 1.2 / 1.1）・any・value で、omniORB C++・omniORBpy・`rustorbpy-dii` との組が両方向で `rustorbcpp` と同じ結果になる（失敗は `long double` と omniORBpy の wchar の既知のものだけ）。CI でも回す
- `cpp/classic/tests/test_dii.cc`（ctest の `classic_dii`）：`ClassicEcho.idl` で、従来型の C++ の DII → 静的なサーバント、DII → DSI、静的なスタブ → DSI。API の項目：`NVList`・`ExceptionList`・`Environment`、`_create_request`、`env()` に入るユーザー例外・リストにない例外・システム例外、`set_exception` のシステム例外、deferred と `send_multiple_requests_*`・`get_next_response`、`arguments` の2回目、値のない Any の送信、コンテキスト、ローカルなオブジェクト、DSI のサーバントの `_this()`
- 相互接続：`interop/impls/rustorbcxx-dii` は `rustorbcxx` のクライアントとサーバーを、スタブの呼び出しを DII に、サーバントを DSI に差し替えて動かす（`interop/impls/rustorbcxx/dii_adapters.h`、環境変数 `RUSTORB_DII=1`）。basic（GIOP 1.2 / 1.1）で、omniORB C++・omniORBpy・JacORB・rustorb の各実装との組を両方向で CI で回す
- `java/src/test/java/org/rustorb/test/DiiTest.java`：basic・any・value の相互接続の項目（`interop/impls/java/interop/DiiAdapters.java`）を、Java の DII → DSI、DII → 静的なサーバント、静的なスタブ → DSI の3通りで回す。API の項目：アクセサーと同じ要求の再送、`_create_request` と例外リスト、システム例外とリストにないユーザー例外、NVList などの `Bounds`、deferred と `get_next_response`、`send_multiple_requests_*`、`ServerRequest` の呼び出し順、値のない `out`、ローカルなオブジェクト、同一 ORB 内。`DiiPiTest.java`：インターセプターの `arguments`・`result`・`exceptions`
- 相互接続：`interop/impls/rustorbjava-dii` は `rustorbjava` のクライアントとサーバーを、スタブの呼び出しを DII に、サーバントを DSI に差し替えて動かす（`interop/impls/java/interop/DiiAdapters.java`、環境変数 `RUSTORB_DII=1`）。basic（GIOP 1.2 / 1.1）・any・value で、omniORB C++・omniORBpy・JacORB・rustorb の各実装との組が両方向で `rustorbjava` と同じ結果になる（失敗は既知のものだけ）。CI でも回す
- `dotnet/tests/Rustorb.Tests/DiiTests.cs`：.NET の DII → 静的なサーバントと DSI、静的なスタブ → DSI、deferred と `get_next_response`、`NVList` と `ExceptionList`、oneway
- `ruby/test/test_dii.rb`：Ruby の DII → 静的なサーバント（out、ユーザー例外、リストにない例外、`_create_request`、deferred、システム例外）と静的なスタブ → DSI。`test_interop.rb` は相互接続の basic と any の項目を、子プロセスで DII と DSI に差し替えて流す
- 相互接続：`interop/impls/rustorbrb-dii`（`interop/impls/rustorbrb/lib/dii_adapters.rb`、環境変数 `RUSTORB_DII=1`）。basic（GIOP 1.2 / 1.1）と any で、omniORB C++・omniORBpy・JacORB・rustorb の各実装との組が両方向で `rustorbrb` と同じ結果になる（失敗は既知のものだけ）。CI でも回す
- 相互接続：`interop/impls/rustorbcs-dii`（`interop/impls/rustorbcs/src/DiiAdapters.cs`、環境変数 `RUSTORB_DII=1`）。basic（GIOP 1.2 / 1.1）で omniORB C++・omniORBpy・JacORB・rustorb の各実装との組が両方向で `rustorbcs` と同じ結果になる。CI でも回す
