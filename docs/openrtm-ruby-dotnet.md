# OpenRTM-aist の Ruby 版と .NET 版：ORB に依存しない C API を C++ 版に重ねる設計

Dec 7, 2026 · @ysuga · #284 の計画、#285 の設計

OpenRTM-aist の RT コンポーネント（RTC）を Ruby と .NET（C#）で書けるようにする。OpenRTM 本体を言語ごとに書き直すのではなく、**OpenRTM-aist（C++）の上に薄い C API を重ね**、Ruby は C 拡張、.NET は P/Invoke でそれを呼ぶ。C API は ORB の型を外に出さないので、下の C++ 版は omniORB でビルドしたものでも rustorb でビルドしたもの（[openrtm-cpp.md](openrtm-cpp.md)）でも同じに動く。Ruby と .NET の側で rustorb を使うのは、IDL から生成した型と CDR のバイト列の変換だけである。

調べたのは OpenRTM-aist の a40758c（2026-12-01）の `src/lib/rtm`。

## 結論

- **C API（`librtmc`）**：OpenRTM-aist C++ の公開 API の上に作る C の共有ライブラリ。外に出すのは不透明なハンドル、文字列、CDR のバイト列、コールバックの関数表だけ。CORBA の型（`_ptr`、`Any`、`TypeCode`）は出さない
- **ORB 非依存**：`librtmc` は標準の従来型 C++ マッピングと OpenRTM の API だけで書き、ORB ごとの分岐を持たない。ORB の違いは OpenRTM がすでに持つ抽象（`CORBA_CdrMemoryStream` など）に任せる。ビルドするときに見つけた OpenRTM（omniORB 版でも rustorb 版でも）に合わせて作る
- **OpenRTM 本体は変えない**：インストール済みの OpenRTM-aist 2.x（`find_package(OpenRTM)`）に対してビルドできる別のプロジェクトにする。Ubuntu の deb や Windows の msi で入れた omniORB 版の OpenRTM でそのまま使える
- **データポート**：型を消した `InPortBase` / `OutPortBase` の派生を C++ 側に作り、コネクタには CDR のバイト列を渡す（OpenRTM のコネクタはもともと `ByteDataStreamBase*` を受ける）。型と CDR の変換は Ruby / .NET の rustorb の生成コードが行う
- **サービスポート**：C++ 側で標準の DSI（提供側）と DII（利用側）を使い、引数は `any` の並びの CDR で受け渡す。通信は C++ の ORB が行い、プロセスの中に ORB は1つ
- **スレッド**：OpenRTM のスレッド（実行コンテキスト、ORB のアップコール、タイマー）から言語側を呼ぶ。Ruby は GVL を取れる専用のディスパッチャーのスレッドに渡し、.NET は関数ポインタでそのまま呼ぶ
- **置き場所**：C API、Ruby、.NET をそれぞれ別のリポジトリに置く（案：`rustorb/openrtm-aist-c`、`rustorb/openrtm-aist-ruby`、`rustorb/openrtm-aist-dotnet`。2026-12-07、ysuga が決定）。C ABI に版を付け、言語側は対応する版の範囲を確かめる

## 2つの案の比較（決めたこと）

| | C API を C++ 版に重ねる（採用） | 言語ごとに rustorb の上へ移植する |
| --- | --- | --- |
| OpenRTM 本体の実装 | C++ 版の1つを共有 | Ruby と .NET で2回書く（Python 版・Java 版と同じ規模） |
| 本家との挙動の一致 | C++ 版そのもの | 移植の品質しだい |
| ORB | C++ 版の ORB（omniORB でも rustorb でも） | rustorb |
| 言語らしい API | 薄いラッパーで作る | そのまま作れる |
| 配布 | ネイティブの OpenRTM C++ が要る | 言語のパッケージだけ |
| 弱いところ | Ruby の GVL、コールバックの寿命、ネイティブの依存 | 保守が2倍、機能の追従が遅れる |

2言語を対象にするので C API を採る（2026-12-06、ysuga）。

## 全体の形

```
 Ruby の RTC                         .NET の RTC
 openrtm gem (Ruby)                  OpenRTM.Aist (C#)
   ├ rustorb gem の生成コード          ├ Rustorb.Corba の生成コード
   │  （RTC::TimedLong など ⇄ CDR）    │  （RTC.TimedLong など ⇄ CDR）
   └ C 拡張 rtmc_ext                   └ P/Invoke（LibraryImport）
          │                                   │
          └──────────── librtmc（C ABI） ──────┘
                    ハンドル・CDR のバイト列・コールバック
                              │
                 OpenRTM-aist C++（libRTC、libcoil）
                              │
                 ORB（omniORB / rustorb / TAO）
```

- 言語側の rustorb のランタイム（`rustorb` gem、NuGet の `Rustorb.Corba`）は、ORB を作らずに CDR の読み書きだけに使う。rustorb のネイティブライブラリ（`rustorb_ffi`）はプロセスに読み込まれるが、そのハンドルが `librtmc` との境界を越えることはない
- OpenRTM が rustorb でビルドされているときは、プロセスに `rustorb_ffi` が2つ（C++ 版が使うものと言語のランタイムが持つもの）入りうる。Ruby の C 拡張は `rustorb_ffi` を静的にリンクしているので、その `rorb_*` の記号を外に出さない（隠す）ようにして、取り違えが起きないようにする。この組み合わせは CI で確かめる

## C API の範囲

名前の接頭辞は `rtmc_`。関数は状態（`rtmc_status`：成功、引数の誤り、状態の誤り、見つからない、OpenRTM の例外、CORBA の例外）を返し、結果は出力引数で返す。文字列は UTF-8 の `const char*`。`librtmc` が返した文字列とバッファは `rtmc_free` で放す。

| 群 | 内容 | OpenRTM の API |
| --- | --- | --- |
| マネージャ | 初期化（`argc` / `argv`）、モジュールの初期化の手続き、activate、run（ブロックする / しない）、shutdown / terminate / join、コンポーネントの生成と削除、設定の取得 | `Manager::init`、`setModuleInitProc`、`activateManager`、`runManager`、`createComponent`、`terminate` |
| ファクトリ | RTC の型の登録（プロファイルのキーと値の列、コールバックの関数表、利用者のデータ） | `Manager::registerFactory` |
| RTC | ライフサイクルのコールバック（`on_initialize`〜`on_rate_changed` の 12 個）、`exit`、インスタンス名、参照の IOR 文字列、所属する実行コンテキストの取得と周期の変更 | `DataFlowComponentBase` の派生 |
| データポート | InPort / OutPort の生成と登録（名前、データ型のリポジトリ ID）、`is_new`、`read`、`write`、ポートのプロパティ、コネクタのリスナー（後の段） | `InPortBase` / `OutPortBase` の派生 |
| サービスポート | CorbaPort の生成と登録、提供するインターフェース（操作の記述と振り分けのコールバック）、利用するインターフェース（呼び出し） | `CorbaPort`、DSI、DII |
| コンフィギュレーション | パラメータの登録（名前と既定値の文字列）、値の取得、変更の通知、コンフィギュレーションセットの切り替え | `bindParameter<std::string>`、`ConfigurationParamListener` |
| ログ | RTC のロガーへの出力（レベルと文字列） | `RTC::Logger` |

最初は入れないもの：SDO サービス、FSM（`StaticFSM`）、複合コンポーネントの作成、言語側で書く実行コンテキストやシリアライザ、ポートの直結（direct）、`ext/` のプラグインの言語側からの操作。

### ハンドルと寿命

- `rtmc_manager`（1つだけ）、`rtmc_component`、`rtmc_inport`、`rtmc_outport`、`rtmc_corbaport`、`rtmc_consumer` は不透明なポインタ。持ち主は C++ 側（RTC はマネージャ、ポートは RTC）で、言語側は解放しない
- 言語側のオブジェクトは `void* user` として C++ 側が持つ。RTC が消えるとき（`on_finalize` の後）に関数表の `destroy(user)` を1度だけ呼ぶ。言語側はそこで固定（Ruby は GC から守る表、.NET は `GCHandle`）を外す
- 関数表は先頭に大きさ（`size`）を持ち、新しい項目を後ろに足しても古い言語側がそのまま動くようにする。`NULL` の項目は C++ 側で既定（`RTC_OK`）を返し、言語側を呼ばない（毎周期の `on_state_update` などで言語側を無駄に起こさない）

```c
typedef struct rtmc_component_vtable {
  uint32_t size;                         /* sizeof(rtmc_component_vtable) */
  void *(*create)(void *factory_user, rtmc_component *comp);   /* 言語側の RTC を作り user を返す */
  void (*destroy)(void *user);
  int32_t (*on_initialize)(void *user);
  int32_t (*on_finalize)(void *user);
  int32_t (*on_startup)(void *user, int32_t ec_id);
  /* on_shutdown, on_activated, on_deactivated, on_execute, on_aborting,
     on_error, on_reset, on_state_update, on_rate_changed も同じ形 */
} rtmc_component_vtable;

rtmc_status rtmc_manager_register_factory(rtmc_manager *m,
    const char *const *profile /* "key", "value", ..., NULL */,
    const rtmc_component_vtable *vt, void *factory_user);
```

`Manager::registerFactory` が受けるのは `RTObject_impl* (*)(Manager*)` という利用者のデータを持たない関数ポインタだけである。OpenRTM を変えないために、`librtmc` は登録の枠（たとえば 256 個）ごとにテンプレートで作った生成関数を持ち、枠の番号から関数表と `factory_user` を引く。枠が足りなくなったら `rtmc_status` で失敗を返す。本家に利用者のデータを渡せる登録（`std::function` など）を足すのは、本家への提案として後で考える。

### データポート

OpenRTM のコネクタ（`OutPortConnector::write(ByteDataStreamBase*)`、`InPortConnector::read(ByteDataStreamBase*)`）は型を知らずにバイト列を送る。型を知っているのは `InPort<T>` / `OutPort<T>` とシリアライザだけなので、`librtmc` はその2つの代わりを作る。

- `rtmc::CdrOutPort : OutPortBase` と `rtmc::CdrInPort : InPortBase`。データ型の名前（`dataport.data_type`）は言語側が渡すリポジトリ ID（`IDL:RTC/TimedLong:1.0` など）で、C++ の RTC や Python の RTC と同じ値になる
- `rtmc::RawCdrStream : ByteDataStreamBase` がバイト列をそのまま持つ。CDR はカプセル化の先頭のバイト順のオクテットのない、オフセット 0 から整列する形（OpenRTM の `CORBA_CdrMemoryStream` と同じ）
- 書き込み：言語側は `rtmc_outport_write(port, encode, ctx)` を呼び、`librtmc` はコネクタごとのバイト順（`serializer.cdr.endian`）に合わせて `encode(ctx, little_endian, sink)` を呼ぶ。同じバイト順のコネクタには同じバイト列を使い回すので、`encode` は多くて2回（ふつうは1回）。`encode` は `rtmc_outport_write` を呼んだスレッドで呼ばれる
- 読み込み：`rtmc_inport_read(port, &bytes, &len, &little_endian)`。バイト列は次の `read` まで有効。言語側はそれを生成コードで値に戻す
- 対象は `cdr` のマーシャリングだけ（ROS などのシリアライザは対象外）。コネクタの種類（`corba_cdr`、`shared_memory`、`data_service` など）と push / pull、バッファのポリシーは C++ 版のものがそのまま効く
- 同じプロセスの直結（`interface_type` の `direct`）は型の付いた `DirectInPortBase<T>` を使うので対象外。`librtmc` のポートはそれを申し出ない

### サービスポート

ORB に依存せずに「操作の名前と引数のバイト列」で呼び / 受けるために、CORBA の標準の DII と DSI を使う。

- **提供側**：`librtmc` が `PortableServer::DynamicImplementation` の派生のサーバント（`rtmc::BridgeServant`）を作り、`CorbaPort::registerProvider` に渡す。言語側は登録のときに**インターフェースの記述**を渡す：リポジトリ ID と基底の ID、操作ごとの名前・oneway か・引数のモードと TypeCode・戻り値の TypeCode・ユーザー例外の TypeCode。TypeCode は CDR に書いた形で渡し、C++ 側が `CORBA_CdrMemoryStream` で `CORBA::TypeCode` に戻す
- 要求が来ると、サーバントは記述から `NVList` を作って引数を受け、in と inout の値を **`any` の並び**（TypeCode と値）として CDR に書いて言語側の `dispatch(user, op_index, args, len, little_endian, reply_sink)` に渡す。言語側は値に戻して実装を呼び、戻り値と out / inout を同じ形で書き返す。ユーザー例外は例外の `any`、システム例外はリポジトリ ID と minor と completed で返す
- **利用側**：`rtmc_corbaport_register_consumer(port, name, type, repo_id, &consumer)`。言語側のスタブは `rtmc_consumer_invoke(consumer, op_desc, args, ...)` を呼び、C++ 側は `_request` で DII の要求を作って送る。返事も `any` の並び
- `any` と CDR の変換は OpenRTM の `CORBA_CdrMemoryStream`（すでに ORB ごとに書かれている）で行うので、`librtmc` に ORB の分岐は要らない。`any` の並びにするのは、C++ 側が型を知らずに値を受け渡すため（TypeCode があれば言語側で読める）
- 最初は、オブジェクト参照を引数・戻り値・`any` の中に持つ操作は扱わない（言語側の生成のときに知らせる）。参照を `librtmc` のハンドルに置き換える表は後の段
- 言語側のスタブとスケルトンは操作の記述から作る。Ruby の生成コードはもともとインターフェースごとに操作の表（`Rustorb::Operation`：名前、引数のモードと TypeCode、例外）を持つので、それをそのまま使える。.NET の生成コードは操作をコードとして書いていて表を持たないので、`-bcsharp` に表を出すオプションを足す。どちらも CORBA の参照を言語側に作らず、`librtmc` を通る薄いスタブとスケルトンを gem / パッケージのランタイムが作る

rustorb でビルドした OpenRTM でこれを使うには、従来型 C++ のランタイムに DII / DSI（`CORBA::Request`、`NVList`、`ServerRequest`、`DynamicImplementation`）が要る。C ABI にはすでにある（`rorb_request_*`、`rorb_server_request_*`）ので、それを包むヘッダを足す。

### コンフィギュレーション

C++ の `bindParameter` はテンプレートで型ごとに文字列から変換する。`librtmc` は全部 `std::string` で登録し、言語側が文字列を自分の型に直す（OpenRTM-aist-Python と同じ考え方）。値の変更は `ConfigurationParamListener`（`ON_UPDATE_CONFIG_PARAM`）から言語側に知らせ、言語側は持っている値を直す。言語側の API は `bind_parameter("gain", 1.0)` のように既定値の型で変換を決める。

## スレッドとコールバック

言語側が呼ばれるのは次のスレッドから。どれも言語側が作ったスレッドではない。

| 呼ぶもの | スレッド |
| --- | --- |
| `on_activated`〜`on_rate_changed`、`on_execute` など | 実行コンテキストのスレッド（`PeriodicExecutionContext` など） |
| `on_initialize`、`on_finalize`、`create`、`destroy` | `createComponent` を呼んだスレッド、または ORB のアップコールのスレッド（`exit` を外から呼ばれたとき） |
| サービスポートの `dispatch` | ORB のアップコールのスレッド |
| コンフィギュレーションの変更 | `on_execute` などの前（実行コンテキストのスレッド）、または ORB のアップコールのスレッド |

### Ruby

- Ruby の外のスレッドは GVL を取れない（`rb_thread_call_with_gvl` は Ruby のスレッドでしか使えない）。そこで rustorb の Ruby のバインディングと同じく、C 拡張が**ディスパッチャーのスレッド**（Ruby のスレッド）を持つ。OpenRTM のスレッドはコールバックを待ち行列に入れて待ち、ディスパッチャーが GVL を取って Ruby のメソッドを呼び、結果を返す
- ディスパッチャーは複数にできる（実行コンテキストごとに1つと、アップコール用に1つ）。1つの RTC の `on_execute` が長く止まっても、別の実行コンテキストやサービスポートの呼び出しは進む。それでも Ruby のコードは GVL のために同時には1つしか動かない
- 受け渡しのたびにスレッドの切り替えが2回入る。目安として 1 kHz の `on_execute` に収まることを測って確かめる。足りなければ、実行コンテキストを Ruby のスレッドで回す形（Ruby のスレッドが `rtmc_ec_tick` を呼び、`ExtTrigExecutionContext` と同じく1周期を進める）を後の段で足す
- `run_manager` などのブロックする呼び出しは GVL を手放す（`rb_thread_call_without_gvl`）。Ruby の例外はコールバックの境界で捕まえて RTC のログに出し、`RTC_ERROR` を返す
- Fiddle や `ffi` gem ではなく C 拡張にする。`ffi` gem も外のスレッドからのコールバックを自前のスレッドに回すが、ディスパッチャーの数や待ち方、例外の扱いを決められない。C 拡張なら rustorb の gem と同じ作りにでき、そのコードも流用できる

### .NET

- 外のスレッドから managed のコードを関数ポインタ（`[UnmanagedCallersOnly]` の静的メソッド）で呼べる。ランタイムがそのスレッドを自動で受け入れるので、ディスパッチャーは要らない
- 言語側のオブジェクトは `GCHandle` で `user` にする。コールバックの中の例外は境界の外に出さず、ログに出して `RTC_ERROR` を返す
- 終わり方：`Manager.Shutdown()` は `librtmc` のマネージャを止め、全部の RTC の `destroy` を待ってから戻る。アプリケーションが先に終わって OpenRTM のスレッドが managed のコードを呼ばないようにする
- .NET 8 以降。NativeAOT でも動くように、リフレクションによるマーシャリングを使わない（`LibraryImport` と関数ポインタ）

### シグナル

`Manager` は SIGINT のハンドラを入れる。Ruby と .NET はそれぞれ自分のハンドラ（`Interrupt`、`Console.CancelKeyPress`）を持つので、`rtmc_manager_init` のフラグで「ホストのハンドラを残す」を選べるようにし、言語側は自分のハンドラから `rtmc_manager_terminate` を呼ぶ。

## 言語側の API

OpenRTM-aist-Python の形（`DataFlowComponentBase` を継承してライフサイクルのメソッドを書く）に合わせ、名前は各言語の流儀にする。

```ruby
require "openrtm"
require "rtc/basic_data_type"   # rustorb-idl -bruby で作った RTC のデータ型

class ConsoleOut < OpenRTM::DataFlowComponentBase
  SPEC = { "implementation_id" => "ConsoleOut", "type_name" => "ConsoleOut",
           "category" => "example", "max_instance" => "1" }

  def on_initialize
    @in = add_in_port("in", RTC::TimedLong)
    bind_parameter("prefix", "value: ")
    RTC::RTC_OK
  end

  def on_execute(ec_id)
    puts "#{config["prefix"]}#{@in.read.data}" if @in.new?
    RTC::RTC_OK
  end
end

manager = OpenRTM::Manager.init(ARGV)
manager.module_init { |m| m.register_factory(ConsoleOut::SPEC, ConsoleOut); m.create_component("ConsoleOut") }
manager.activate
manager.run
```

```csharp
public sealed class ConsoleIn : DataFlowComponentBase
{
    private OutPort<RTC.TimedLong> _out = null!;
    public override ReturnCode OnInitialize()
    {
        _out = AddOutPort<RTC.TimedLong>("out");
        return ReturnCode.RtcOk;
    }
    public override ReturnCode OnExecute(int ecId)
    {
        _out.Write(new RTC.TimedLong(default, int.Parse(Console.ReadLine()!)));
        return ReturnCode.RtcOk;
    }
}
```

- RTC のデータ型（`BasicDataType.idl`、`ExtendedDataTypes.idl`、`InterfaceDataTypes.idl`）の生成コードは各パッケージに入れる。利用者の IDL は `rustorb-idl -bruby` / `-bcsharp` で作る
- RTC の IDL（`RTC.idl`、`SDOPackage.idl` など）のスタブは言語側には要らない（RTC の CORBA の面は C++ 側が持つ）

## 置き場所とパッケージ

| もの | 置き場所 | 配布 |
| --- | --- | --- |
| `librtmc`（C API、C++ で実装） | `rustorb/openrtm-aist-c`（案） | ソースと CMake。OpenRTM をインストールした環境でビルドする。Windows と Ubuntu の omniORB 版の OpenRTM 2.0 向けのビルド済みのものをリリースに付ける |
| Ruby（gem `openrtm-aist`、C 拡張） | `rustorb/openrtm-aist-ruby`（案） | RubyGems。C 拡張は `librtmc` にリンクする（インストール済みを探すか、ビルド済みを同梱） |
| .NET（`OpenRTM.Aist`） | `rustorb/openrtm-aist-dotnet`（案） | NuGet。`librtmc` は `runtimes/<rid>/native` に入れるか、インストール済みを探す |

- 3つのリポジトリに分ける（2026-12-07、ysuga が決定）。そのため C ABI に版を付ける：`rtmc_abi_version()` が `major.minor` を返し、ヘッダの `RTMC_ABI_MAJOR` / `RTMC_ABI_MINOR` と比べる。互換のない変更は major を上げ、関数や関数表の項目を足すだけなら minor を上げる（関数表は先頭の `size` で古い言語側とも動く）。言語側は読み込むときに確かめ、合わなければ分かるエラーにする
- C ABI を変える PR は `openrtm-aist-c` に先に入れて版を出し、Ruby と .NET はそれぞれの PR で追う。CI では言語側が `openrtm-aist-c` の決めたタグ（またはコミット）を取ってビルドする
- `librtmc` は OpenRTM（LGPL）にリンクする。ライセンスは OpenRTM と同じ LGPL-2.1-or-later を案とする（本家に入れる道を残す）。Ruby と .NET の部分は rustorb と同じ MIT OR Apache-2.0
- ネイティブの OpenRTM と ORB はパッケージに入れない（ビルド済みの `librtmc` は特定の版の OpenRTM に結びつくので、対応する版を README に書く）

## テスト

- `librtmc` の C の単体テスト：マネージャを立て、C で書いた RTC と C++ の `OutPort<TimedLong>` / `InPort<TimedLong>` を同じプロセスでつなぐ。サービスポートは C++ の `MyService` の提供側・利用側とつなぐ
- 相互接続：Ruby と .NET の ConsoleIn / ConsoleOut、SeqIn / SeqOut、MyServiceProvider / Consumer を、C++ の RTC と OpenRTM-aist-Python の RTC と別プロセスで両方向につなぐ。下の OpenRTM は **omniORB 版と rustorb 版の両方**（`interop/run-openrtm.sh` のイメージには omniORB 版の OpenRTM C++ がある）。rtshell で接続、activate、コンフィギュレーションの変更、`exit` を確かめる
- Ruby のディスパッチャーの負荷：1 kHz の `on_execute` と、同時のサービスポートの呼び出し

## 進め方（#284 のサブ issue）

| issue | 内容 | リポジトリ |
| --- | --- | --- |
| #285 | この設計（合意したら実装へ） | rustorb |
| #286 | rustorb の Ruby / .NET：ORB なしで値と CDR を変換する公開 API（`Rustorb::Cdr.encode(type, value, little_endian:)` など）、`-bcsharp` の操作の表 | rustorb、rustorb-idl |
| #287 | 従来型 C++ の DII / DSI（rustorb でビルドした OpenRTM でサービスポートを使うため） | rustorb |
| #288 | `librtmc` の土台：マネージャ、ファクトリ、ライフサイクル、ログ、コンフィギュレーション、ABI の版、C の単体テスト | openrtm-aist-c |
| #289 | `librtmc` のデータポート | openrtm-aist-c |
| #290 | `librtmc` のサービスポート（DSI / DII の橋） | openrtm-aist-c |
| #291 | Ruby の gem（C 拡張とディスパッチャー、例） | openrtm-aist-ruby |
| #292 | .NET のパッケージ（例） | openrtm-aist-dotnet |
| #293 | 相互接続のテスト（omniORB 版と rustorb 版の OpenRTM、C++・Python の RTC と） | openrtm-aist-ruby、openrtm-aist-dotnet（各リポジトリの CI） |
| #294 | リリース（RubyGems、NuGet、ビルド済みの `librtmc`）とドキュメントのサイト | 3つのリポジトリ、rustorb.github.io |

#286 と #287 は rustorb の中なので、新しいリポジトリができるのを待たずに始められる。

## 決めること

- **3つのリポジトリの名前**：案は `rustorb/openrtm-aist-c`、`rustorb/openrtm-aist-ruby`、`rustorb/openrtm-aist-dotnet`。ysuga が作る
- **`librtmc` のライセンス**：案は LGPL-2.1-or-later（OpenRTM と同じ）
- **パッケージの名前**：案は gem `openrtm-aist`、NuGet `OpenRTM.Aist`（どちらも空いているかを登録の前に確かめる）
- **言語側の名前の流儀**：案は Ruby が `on_execute` / `add_in_port`、.NET が `OnExecute` / `AddInPort`（各言語の流儀。Python 版の `onExecute` には合わせない）
