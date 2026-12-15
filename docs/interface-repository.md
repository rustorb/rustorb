# Interface Repository：読み取り専用の IFR と、IDL との行き来の設計

Dec 7, 2026 · @ysuga · [#301](https://github.com/rustorb/rustorb/issues/301) の計画、[#302](https://github.com/rustorb/rustorb/issues/302) の設計

rustorb に CORBA の Interface Repository（IFR、CORBA 3.4 Part 1 の 14 章）を部分的に入れる。IFR は「この ORB で使っている IDL の定義」を CORBA オブジェクトとして公開するサービスで、リポジトリ ID から型や操作の定義を実行時に引ける。これまで rustorb は IFR を対象外にしていて、`_interface` は `INTF_REPOS` を返していた（[corba-compliance.md](corba-compliance.md)）。

この文書は計画と設計である。実装の進み具合は [#301](https://github.com/rustorb/rustorb/issues/301) にある（`rustorb-ifr` クレートは [#304](https://github.com/rustorb/rustorb/issues/304)、下の「実装で決めたこと（#304）」。デーモンは [#305](https://github.com/rustorb/rustorb/issues/305)、下の「デーモン」。コアの `_interface` などは [#306](https://github.com/rustorb/rustorb/issues/306)、下の「実装で決めたこと（#306）」。ほかの ORB との相互接続は [#307](https://github.com/rustorb/rustorb/issues/307)、下の「相互接続で確かめたこと（#307）」。書き戻しの `rustorb-ifr2idl` は [#309](https://github.com/rustorb/rustorb/issues/309)、下の「実装で決めたこと（#309）」）。

## 結論

- **読み取り専用の IFR** を作る。`lookup_id`・`lookup`・`contents`・`describe` 系・TypeCode と、`Object::_interface`（`get_interface`）を扱う。書き込みの API（`create_*`、属性の設定、`move`、`destroy`）は最初は作らない。CCM の定義（`ComponentIR`）は対象外のまま
- **サーバーは `rustorb-ifr` クレート**として rustorb リポジトリに置く（`rustorb-naming` と同じ形、MIT OR Apache-2.0）。GPL の idl_parser には依存しない
- **IDL の中身は `rustorb-idl -bifr` が「IFR データファイル」に書き出す**。IFR はそのファイルを読むだけで、IDL を自分では解析しない。ファイルの形式はこの文書で決め、生成器の出力はデータなので GPL の対象にならない（生成コードと同じ扱い）
- **IFR から IDL への書き戻し**を rustorb-idl に足す（`rustorb-ifr2idl`）。離れた IFR をたどって IDL のテキストを作り、そこからスタブを生成する。複数のホストの IFR を読んだときは、同じリポジトリ ID で中身が違う定義を見つけて報告する
- IFR は**ふつうの CORBA サービス**なので、読む側も `_interface` を呼ばれる側も rustorb でなくてよい。omniORB で動いている RTC のホストに `rustorb-ifr` を1つ立てるだけでも使える

## 使い方の想定

複数のホストがそれぞれ ORB と IFR を動かす。統合する側のツールは各ホストの IFR を読み、そこで使われている IDL を知り、スタブを生成するか DII で呼び出す。

```
 ホスト A                         ホスト B
 ┌──────────────────────┐       ┌──────────────────────┐
 │ サーバー（任意の ORB）  │       │ サーバー（任意の ORB）  │
 │ rustorb-ifr           │       │ rustorb-ifr           │
 │   ← A.ifr.json        │       │   ← B.ifr.json        │
 └──────────▲───────────┘       └──────────▲───────────┘
            │ lookup_id / contents / describe │
            └──────────────┬─────────────────┘
                 統合する側のホスト
                 rustorb-ifr2idl → merged.idl → rustorb-idl -bpython など
                 または DII（create_operation_list）
```

1. 各ホストで、使っている IDL を `rustorb-idl -bifr` にかけて `*.ifr.json` を作り、`rustorb-ifr -load` で起動する
2. 統合する側で `rustorb-ifr2idl corbaloc::hostA:PORT/InterfaceRepository corbaloc::hostB:PORT/InterfaceRepository -o idl/` を実行する。定義が食い違っていればここで止まる
3. できた IDL から `rustorb-idl -b...` でスタブを作る

OpenRTM では、RTC のポートがデータ型やサービスインターフェースのリポジトリ ID（`IDL:RTC/TimedLong:1.0` など）をすでに公開している。ツールはその ID をロボットの IFR の `lookup_id` に渡せば、型の構造や操作の一覧を得られる。この経路は `_interface` を使わないので、RTC の ORB が IFR を知らなくても動く。

## 対象の範囲

| | 最初の版 | メモ |
| --- | --- | --- |
| `Repository`：`lookup_id`、`get_primitive`、`get_canonical_typecode` | ○ | |
| `Container`：`lookup`、`contents`、`lookup_name`、`describe_contents` | ○ | |
| `Contained`：`id`・`name`・`version`・`defined_in`・`absolute_name`・`containing_repository` の取得、`describe` | ○ | |
| `IRObject::def_kind`、`IDLType::type` | ○ | |
| module、const、typedef、struct、union、enum、exception、native | ○ | |
| interface（抽象・ローカルを含む）、属性（取得・設定の例外を含む）、操作、`describe_interface`・`describe_ext_interface`、`is_a` | ○ | オブジェクトは `Ext*` の型で公開する |
| valuetype、value box、`describe_value`・`describe_ext_value` | ○ | |
| 名前のない型：`PrimitiveDef`・`StringDef`・`WstringDef`・`FixedDef`・`SequenceDef`・`ArrayDef` | ○ | `type_def` などの属性が返すので必要 |
| `Object::_interface`、`ORB::create_operation_list` | ○ | コア（#306）、Python（#308）、C++（C++11 と従来型）・Java・Ruby・.NET（#310）。C は需要を見て決める |
| 書き込み：`create_*`、属性の設定（`_set_*`）、`move`、`destroy` | × | 呼ばれたら `NO_IMPLEMENT` |
| CCM：`ComponentIR` の全部 | × | rustorb 全体で対象外 |
| 動いている IFR への追加・更新 | × | データファイルを足して起動し直す。将来の候補 |

`DefinitionKind` の列挙は、CCM の種類（`dk_Component` など）も含めて仕様どおりに全部持つ。列挙の値がワイヤー上の番号になるので、削ると後ろの番号がずれるためである。

## 全体の構成

```
 Foo.idl ──► rustorb-idl -bifr ──► Foo.ifr.json          （rustorb-idl、GPL。idl_parser を使う）
                                       │ ファイルを読むだけ
                                       ▼
                              rustorb-ifr（クレート＋デーモン） （rustorb、MIT OR Apache-2.0）
                                       │ IIOP（標準の IFR インターフェース）
                                       ▼
 IFR のクライアント：rustorb-ifr2idl、他の ORB のツール、_interface を解決する ORB
```

| 置き場所 | 中身 | ライセンス |
| --- | --- | --- |
| `rustorb/rustorb` `crates/rustorb-ifr` | モデル、データファイルの読み込み、IFR のサーバント、Rust のクライアント、デーモン `rustorb-ifr` | MIT OR Apache-2.0 |
| `rustorb/rustorb` `crates/rustorb-core` | `_interface`、`get_interface`、`create_operation_list` | MIT OR Apache-2.0 |
| `rustorb/rustorb-idl` | `-bifr` backend、`rustorb-ifr2idl` | GPL-3.0-or-later |

`rustorb-ifr` が依存するのは `rustorb-core` と JSON の読み込み（`serde_json`）だけにする。

## IFR データファイル

`rustorb-idl -bifr Foo.idl` が `Foo.ifr.json` を書く。形式は JSON にする。Python の生成器が追加の依存なしで書け、人が読めて、差分が取りやすい。

- `#include` した IDL の定義も同じファイルに入れる（1つのファイルで閉じる。`-brust` と同じ考え方）。参照先が必ず解決できるので、IFR はファイル単位で検証できる
- 定義は宣言の順に並べる。IFR の `contents` はこの順で返し、書き戻しも同じ順で出す
- 各定義は、種類・名前・リポジトリ ID・版を持つ。module の直下（と module の外）の定義は、定義元の IDL ファイル名も持つ。ファイル名は食い違いを報告するときに使う
- 型の参照は、名前のある型ならリポジトリ ID、名前のない型（`sequence<long>`、`string<8>`、配列、`fixed`）はその場に構造を書く
- 定数の値は、型に応じた JSON の値で持つ（`long long` と `fixed` は文字列）。式は残らない
- 形式の版（`"rustorb_ifr": 1`）を先頭に持つ。読む側は知らない版を拒否する

```json
{
  "rustorb_ifr": 1,
  "generator": "rustorb-idl",
  "source": "BasicDataType.idl",
  "definitions": [
    { "kind": "module", "name": "RTC", "id": "IDL:RTC:1.0", "version": "1.0",
      "contents": [
        { "kind": "struct", "name": "Time", "id": "IDL:RTC/Time:1.0", "version": "1.0",
          "file": "BasicDataType.idl",
          "members": [
            { "name": "sec",  "type": { "kind": "ulong" } },
            { "name": "nsec", "type": { "kind": "ulong" } } ] },
        { "kind": "struct", "name": "TimedLong", "id": "IDL:RTC/TimedLong:1.0", "version": "1.0",
          "file": "BasicDataType.idl",
          "members": [
            { "name": "tm",   "type": { "ref": "IDL:RTC/Time:1.0" } },
            { "name": "data", "type": { "kind": "long" } } ] }
      ] }
  ]
}
```

### 形式の詳細（版 1）

[#303](https://github.com/rustorb/rustorb/issues/303) で決めた。rustorb-idl の `-bifr`（`python/rustorb_idl/ifr_backend.py`）が書き、`rustorb-ifr` が読む。例の全体は rustorb-idl の `tests/golden/ifr/`（`tests/idl/IfrMapping.idl` から作ったもの）にある。

**最上位**

| キー | 値 |
| --- | --- |
| `rustorb_ifr` | 形式の版。今は `1` |
| `generator` | 書いたもの（`"rustorb-idl"`）。版の番号は入れない（リリースのたびに出力が変わらないように） |
| `source` | rustorb-idl に渡した IDL ファイルの名前 |
| `definitions` | module の外にある定義（module を含む）。宣言の順 |

**定義に共通のキー**

| キー | 値 |
| --- | --- |
| `kind` | 種類。IFR の `DefinitionKind` から `dk_` を除いて小文字にしたもの（下の表） |
| `name` | IDL の名前 |
| `id` | リポジトリ ID（`#pragma prefix`・`#pragma ID`・`#pragma version` を反映したもの） |
| `version` | 版。`IDL:` 形式の ID なら最後の `:` の後ろ、それ以外の形式なら `"1.0"` |
| `file` | 定義元の IDL ファイル名（パスを除いたもの）。module の直下と module の外の定義だけが持ち、その中に入れ子になった定義は外側と同じファイル。module は複数のファイルで開き直せるので持たない |
| `contents` | 中に定義されたもの。宣言の順。module・interface・valuetype は必ず持ち、struct・union・exception は中に型を定義したときだけ持つ（ないときは空とみなす） |

module は開き直しても1つにまとめる（`#include` した側のファイルで開き直した module も同じ）。前方宣言はそれだけの定義を作らない。前方宣言だけで本体のない型はエラーにする（IFR がその型を説明できないため）。

**種類ごとのキー**

| `kind` | IFR | 追加のキー |
| --- | --- | --- |
| `module` | `ModuleDef` | `contents` |
| `constant` | `ConstantDef` | `type`、`value`（下の「値」） |
| `struct` | `StructDef` | `members`：`[{name, type}]` |
| `exception` | `ExceptionDef` | `members`：`[{name, type}]` |
| `union` | `UnionDef` | `discriminator`（型）、`members`：`[{name, type, labels, default?}]` |
| `enum` | `EnumDef` | `members`：列挙子の名前の配列 |
| `alias` | `AliasDef`（typedef） | `type` |
| `native` | `NativeDef` | なし |
| `interface`、`abstract_interface`、`local_interface` | `InterfaceDef` とその Ext 版、`AbstractInterfaceDef`、`LocalInterfaceDef` | `bases`：直接の基底の ID の配列、`contents` |
| `operation` | `OperationDef` | `result`（型）、`mode`（`"normal"` か `"oneway"`）、`params`：`[{name, type, mode}]`（`mode` は `"in"`・`"out"`・`"inout"`）、`exceptions`：ID の配列、`contexts`：文字列の配列 |
| `attribute` | `AttributeDef`（`ExtAttributeDef`） | `type`、`mode`（`"normal"` か `"readonly"`）、`get_exceptions`・`put_exceptions`：ID の配列（`getraises`・`setraises`、readonly の `raises` は `get_exceptions`） |
| `value` | `ValueDef`（`ExtValueDef`） | `abstract`・`custom`・`truncatable`（真偽値）、`base`（具象の基底の ID か `null`）、`abstract_bases`（抽象の基底の ID の配列）、`supports`（interface の ID の配列）、`initializers`：`[{name, params: [{name, type}], exceptions}]`、`contents` |
| `value_member` | `ValueMemberDef` | `type`、`access`（`"public"` か `"private"`）。valuetype の `contents` にだけ現れる。ID は valuetype の ID の名前の後ろに `/メンバー名` を足し、版を `1.0` にしたもの |
| `value_box` | `ValueBoxDef` | `type` |

interface の `contents` には、operation・attribute と、中で定義した型・定数・例外が宣言の順に混ざって入る（IFR の `contents` と同じ）。valuetype の `contents` には、それに加えて `value_member` が入る。initializer（`factory`）は IFR で `Contained` ではないので `initializers` に分ける。

union の `labels` は、その member の `case` のラベルの値の配列。`default:` の member は `"default": true` を持ち（ほかの member は持たない）、`default:` だけなら `labels` は空。IFR の `UnionMember` はラベル1つにつき1つなので、読む側は `labels` を展開し、`default` はラベルを octet の 0 として足す。

**型**

| 型 | JSON |
| --- | --- |
| 名前のある型（typedef、struct、union、enum、exception、interface、valuetype、value box、native） | `{"ref": "IDL:..."}`。同じファイルの中の定義の ID を指す |
| 基本型 | `{"kind": K}`。K は IFR の `PrimitiveKind` から `pk_` を除いたもの：`void`、`short`、`long`、`ushort`、`ulong`、`longlong`、`ulonglong`、`float`、`double`、`longdouble`、`boolean`、`char`、`wchar`、`octet`、`any`、`objref`（`Object`）、`TypeCode`、`Principal`、`value_base`（`ValueBase`） |
| `string`、`wstring` | 上限なしは `{"kind": "string"}`（`PrimitiveDef`）、上限ありは `{"kind": "string", "bound": 8}`（`StringDef`）。`wstring` も同じ |
| `sequence` | `{"kind": "sequence", "bound": N, "element": 型}`。上限なしは `bound` が 0 |
| 配列 | `{"kind": "array", "length": N, "element": 型}`。多次元の配列は、外側の次元から入れ子にする（`long m[2][3]` は長さ 2 の配列で、要素が長さ 3 の配列） |
| `fixed` | `{"kind": "fixed", "digits": D, "scale": S}` |

**値**（定数の `value` と union のラベル）は、typedef をたどった後の型で決める。

| 型 | JSON |
| --- | --- |
| `short`・`long`・`unsigned short`・`unsigned long`・`octet` | 数 |
| `long long`・`unsigned long long` | 10 進の文字列（JSON の数は倍精度に丸められることがあるため） |
| `float`・`double`・`long double` | 数。NaN と無限大は文字列 `"NaN"`・`"Infinity"`・`"-Infinity"` |
| `boolean` | `true` / `false` |
| `char`・`wchar`・`string`・`wstring` | 文字列 |
| `fixed` | 10 進の文字列（`"12.50"`）。型の `digits`・`scale` は書かれた値の桁数 |
| enum | 列挙子の名前 |

**エラーにするもの**：IFR に置き場のないもの（`bitmask`、`bitset`、`int8`、`map`、struct の継承）、本体のない前方宣言、GIOP で表せないアノテーション（`@optional` など、ほかの backend と同じ）。それ以外のアノテーション（`@key` など）は捨てる。`-Wbami` は使えない。

### 複数のファイルを読むとき

1つの IFR に複数のデータファイルを読ませると、共通の IDL（`BasicDataType.idl` など）の定義が重なる。

- 同じリポジトリ ID で**中身が同じ**定義は1つにまとめる
- 同じリポジトリ ID で**中身が違う**定義は読み込みエラーにし、両方のファイル名と IDL ファイル名を出す。IFR は起動しない
- module は開き直せるので、中身を合わせる

「中身が同じ」は構造で比べる。定義元のファイル名や並び順の違いは無視する。

## rustorb-ifr クレート

`rustorb-naming` と同じ形にする。

```
crates/rustorb-ifr/
  src/lib.rs
  src/idl/interface_repository.rs   rustorb-idl -brust の出力（チェックイン）
  src/model.rs                      定義の木、リポジトリ ID の索引、TypeCode の組み立て
  src/load.rs                       データファイルの読み込みと検証、複数ファイルの統合
  src/server.rs                     InterfaceRepository::start(orb, model)
  src/client.rs                     型付きのクライアント
  src/bin/rustorb-ifr.rs            デーモン
```

- **IFR の IDL**：仕様の 14.8 から `ComponentIR` を除いたものを IDL ファイルとして持ち、`rustorb-idl -brust` でスタブとスケルトンを生成してチェックインする。`module CORBA`・`#pragma prefix "omg.org"`・`TypeCode` や `any` を含む IDL なので、生成器や idl_parser が通らない箇所が出るかもしれない。idl_parser の不具合は別プロジェクトに報告し、ここでは直さない
- **モデル**：読み込んだ定義を木で持ち、リポジトリ ID と絶対名の索引を作る。変更しないので、起動後はロックなしで読める。TypeCode は起動時に組み立てる（再帰する型を含む）
- **オブジェクトの持ち方**：定義は数が多いので、1つの POA（PERSISTENT、USER_ID、NON_RETAIN）と ServantLocator で全部を配る。オブジェクト ID は「種類＋リポジトリ ID」。名前のない型と基本型は、構造を正規化して符号化したものを ID にする。同じデータで起動し直せば、前のオブジェクト参照がそのまま使える
- **Repository**：単純キー `InterfaceRepository` で公開する（`corbaloc::host:port/InterfaceRepository`）
- **Ext 系**：interface は `ExtInterfaceDef`（抽象・ローカルはそれぞれの Ext 版）、属性は `ExtAttributeDef`、valuetype は `ExtValueDef` として公開する。CORBA 2 の頃のクライアントは基底の `InterfaceDef` などとして読める
- **`get_canonical_typecode`**：リポジトリ ID だけの TypeCode を、リポジトリにある完全なものに置き換えて返す。リポジトリにない ID はそのまま残す
- **書き込みの操作**：全部同じシステム例外を返す。スケルトンには操作として存在させ、`BAD_OPERATION` にはしない

### 実装で決めたこと（#304）

仕様に細かい定めがない、または選べるところは次のようにした。

- **オブジェクト ID**：定義は `def:<kind>:<リポジトリ ID>`（`kind` はデータファイルの種類の名前）、名前のない型と基本型は `type:<正規形>`（`long`、`string<8>`、`sequence<long,0>`、`array<array<long,3>,2>`、`fixed<9,2>`。中のリポジトリ ID は `@長さ:ID` と書く）、Repository は `InterfaceRepository`。モデルにない ID への要求は `OBJECT_NOT_EXIST`
- **継承したもの**：interface の `contents`・`lookup_name`・`describe_contents` は、`exclude_inherited` が偽なら、自分の中身のあとに基底の interface の中身を深さ優先で（同じものは1回）並べる。valuetype は具象の基底と抽象の基底を同じように扱う。`describe_interface`・`describe_ext_interface` の操作と属性も継承したものを含む。`describe_value`・`describe_ext_value` は自分のものだけ
- **`lookup`**：`::` で始まる名前は Repository から、それ以外はその container から探し、最初の名前が見つからなければ外側のスコープへ広げる（IDL の名前の解決と同じ）
- **`lookup_name`**：`levels_to_search` が 1 ならその container だけ、-1 なら中の container をすべてたどる
- **`describe`**：属性は `AttributeDescription`（例外まで欲しいときは `ExtAttributeDef::describe_attribute`）、value member は `ValueMember`、struct・union・enum・typedef・native・value box は `TypeDescription`
- **`is_a`**：interface は自分・すべての基底と、具象の interface なら `CORBA::Object` に真。valuetype は自分・基底・`supports` の interface とその基底・`ValueBase` に真
- **`get_canonical_typecode`**：リポジトリ ID を持つ TypeCode はリポジトリにあるものに置き換え、`sequence` と配列は要素を置き換えて組み立て直す。struct の中のメンバーまでは置き換えない
- **union の `members`**：データファイルのラベルを1つずつ展開し、`default` のメンバーはラベルを octet の 0 にする
- **テストのデータ**：`crates/rustorb-ifr/tests/data/` は rustorb-idl の `tests/golden/ifr/` の写し。形式を変えたら写し直す

### デーモン

```
rustorb-ifr [-start [PORT]] -load Foo.ifr.json [-load ...] [-load-dir DIR] [-ignoreport]
```

- 既定のポートは **12809**。`-start` がないとき、`-start` にポートを書かないときもこのポートで待ち受ける。起動時に読んだ定義の数、`corbaloc:` の URL、IOR を標準エラーに出す。`-ORBendPoint` などの `-ORB` オプションは `rustorb-names` と同じに受ける（`-ORBendPoint` があればそちらで待ち受け、`-ignoreport` なら `-ORBendPoint` だけで待ち受ける）
- `-load` と `-load-dir` は何度でも書ける。`-load-dir` はそのディレクトリの `*.ifr.json` を名前順に読む（下のディレクトリはたどらない）。どちらもないときは使い方の誤り（終了コード 2）、ファイルが読めない・形式が違う・同じ ID の定義が食い違うときは起動しない（終了コード 1）
- クライアントは `-ORBInitRef InterfaceRepository=corbaloc::host:12809/InterfaceRepository`、または `-ORBDefaultInitRef corbaloc::host:12809` で `resolve_initial_references("InterfaceRepository")` から見つける（`crates/rustorb-ifr/tests/daemon.rs` で確かめる）
- リリースでは `rustorb-native` のアーカイブの `bin/` と、`rustorb-ifr-<版>-<環境>` のアーカイブに入れる（`rustorb-names` と同じ）
- 状態はデータファイルだけなので、ログや永続化のディレクトリは持たない。定義を変えるときは、ファイルを差し替えて起動し直す
- アプリケーションに埋め込むこともできる（`InterfaceRepository::start`）。サーバーのプロセスが自分の IDL の IFR を兼ねる使い方ができる

## `_interface` と `get_interface`

- **サーバー側**：オブジェクトへの暗黙の操作 `_interface` を受けたら、ORB の初期参照 `InterfaceRepository`（`-ORBInitRef InterfaceRepository=corbaloc::host:port/InterfaceRepository`）に `lookup_id(サーバントのリポジトリ ID)` を送り、返ってきた参照をそのまま返す。初期参照がない、IFR に届かない、定義がない場合は `INTF_REPOS`（minor は仕様の表に合わせる）。コアは `rustorb-ifr` に依存できないので、この1つの呼び出しだけをコアの中に直接書く
- **クライアント側**：`ObjectRef::get_interface()` が `_interface` を送る。型付きの `InterfaceDef` への絞り込みは `rustorb-ifr` の側で行う
- **`ORB::create_operation_list(OperationDef)`**：`OperationDef` の `params` から DII の `NVList` を作る。[orb-operations.md](orb-operations.md) で IFR がないために入れなかったもの
- Python は `Object._get_interface()` と、標準の Python マッピングどおり `CORBA` モジュールの IFR の型（#308）。C++（C++11 と従来型）・Java・Ruby・.NET も同じものをそろえる（#310）

### 実装で決めたこと（#306）

- **minor コード**：`INTF_REPOS` の minor 1（Interface Repository が使えない）と 2（インターフェースの項目がない）。`rustorb_core::minor::INTF_REPOS_NOT_AVAILABLE`・`NO_INTERFACE_ENTRY`。初期参照がない、`corbaloc` が解けない、`lookup_id` が例外になる（届かない、時間切れなど）はすべて 1、`lookup_id` が nil を返したら 2。どちらも `COMPLETED_NO`。届かないときの元の例外はログ（warning）に出す
- **毎回引く**：`_interface` のたびに初期参照を解いて `lookup_id` を送る。結果は持っておかない（IFR を差し替えたらすぐ反映される。`_interface` は頻繁に呼ぶ操作ではない）。時間切れは ORB の呼び出しの時間切れに従う
- 返すのは `lookup_id` が返した参照そのもの（rustorb-ifr なら型 ID は `ExtInterfaceDef`）。種類が interface かどうかは確かめない
- IFR が同じ ORB にあっても（`InterfaceRepository::start` を埋め込み、初期参照が自分を指す）、upcall のスレッドから同じ ORB に呼ぶだけなので動く（テストあり）
- **クライアント**：`ObjectRef::get_interface()`・`get_interface_async()` は `Option<ObjectRef>` を返す。型付きは `rustorb_ifr::client::interface_of(&obj)`（`InterfaceDef` に呼び出しなしで絞る）
- **`Orb::create_operation_list(&ObjectRef)`**：コアは `rustorb-ifr` の型を知らないので `OperationDef` の参照を受け取り、`_get_params` を1回呼んで `ParDescriptionSeq` を読む。返すのは `Vec<NamedValue>`（DII の `NVList`）で、名前・モード（`PARAM_IN`/`OUT`/`INOUT` → `ArgMode::In`/`Out`/`InOut`）・TypeCode を持ち、値は `Value::Void`。`in` の引数は値を入れてから `DiiRequest::arguments_mut` に渡す。型付きは `rustorb_ifr::client::create_operation_list(&orb, &op)`

### 実装で決めたこと（#308）

Python の設計は [python-binding.md](python-binding.md) の「Interface Repository」。要点：

- IFR のスタブは `crates/rustorb-ifr/idl/InterfaceRepository.idl` を `rustorb-idl -bpython` で生成した `python/rustorb/ir_idl.py`（`python/generate-ir.sh`）。Rust のスタブ（`tools/generate-rust.sh`）と同じ IDL から作る。ComponentIR はない
- `CORBA` モジュールに入れるが、最初に IFR の名前を使ったときに読み込む（約 20 ms かかるため）。スケルトンは `rustorb.CORBA__POA`
- `StructMember`・`UnionMember`・`ValueMember` は手書きのクラスをやめて生成したクラスにし、`type_def` などを省ける既定値を付けた
- `Object._get_interface()` は `_interface` を送るだけ（サーバー側はコア）。#307 の表の omniORB のクライアントのように自分の IFR に問い合わせ直すことはしない
- `ORB.create_operation_list(oper)` は `_get_params` を1回呼んで `NVList` を作る（値は `None` の `Any`）
- omniORBpy 互換シムの `omniORB.ir_idl` は、これを読み込むだけのモジュール
- 相互接続（`interop/run-ifr-probe.sh`）に rustorb の Python のクライアント（`impls/rustorbpy/ifr-probe`、omniORBpy のプローブの import を替えたもの）とサーバーを加えた。Python のクライアントは `long double`・`wchar`・`wstring`・local interface も含めて全定義を読める（ほかの ORB との違いは下の表のとおり、相手側の制約）

### 実装で決めたこと（#310）

C++（C++11 と従来型）・Java・Ruby・.NET も、Python と同じものをそろえた：IFR の IDL から生成したスタブ、`_get_interface`、`create_operation_list`。

- **C ABI**：`rorb_object_get_interface(obj, &result, &exc)` を足した（`_interface` を送るだけ。サーバー側はコア）。Java・.NET・Ruby・C++ はどれもこれを呼ぶ
- **スタブの元**：どの言語も `crates/rustorb-ifr/idl/InterfaceRepository.idl` から生成する。ComponentIR はない
- **ランタイムが持つ定義**：`StructMember`・`UnionMember`・`ValueMember`・`PRIVATE_MEMBER`・`PUBLIC_MEMBER`・`ParameterMode` は、TypeCode を作る ORB の操作（`create_struct_tc` など）や Portable Interceptors のためにランタイムが前から持っている。C++11・C#・Ruby では生成コードがこれらの定義を出さず（TypeCode、コーデック、ヘルパーは出す）、ランタイムの側に IFR の IDL どおりのメンバー（`type_def`、`ValueMember` の `id`・`defined_in`・`version`）とアクセサーを足した。前からあるコンストラクター（`type_def` なし）はそのまま使える。生成コードの側の変更は rustorb-idl（rustorb/rustorb-idl#33）。Java と Python はランタイムの手書きのクラスをやめて生成したものにした（フィールドは同じ）
- **C++11**：ランタイムはヘッダーだけなので、IFR のスタブは持たない。使うプログラムは CosNaming と同じく `$(rustorb-idl --idl-dir)/InterfaceRepository.idl` を `-bc++11` で生成してリンクする。`obj->_get_interface()` は `CORBA::InterfaceDef` を既定の型引数にしたテンプレートで、呼ぶところでスタブのヘッダーが見えていればよい（サーバーに `_is_a` は聞かない）。`orb->create_operation_list(op)` は `NVList` を返す（`create_list` と同じ形）。`CORBA::ParameterMode` は `<rustorb/pi.h>` から `<rustorb/corba.h>` に移した
- **従来型の C++**：同じく `-bcxx` で生成する。`CORBA::InterfaceDef_var i = obj->_get_interface();`、`orb->create_operation_list(op, list.out());`（どちらもテンプレート）
- **Java**：`org.omg.CORBA` の IFR のクラス（`Repository`、`InterfaceDef`、`*Package` など）をランタイムに入れた（`java/generate-stubs.sh`、チェックイン）。`_get_interface_def()` が `InterfaceDef` の参照を返す（`InterfaceDefHelper.narrow` で絞る）。`ORB.create_operation_list(Object)` は `OperationDef` に（問い合わせずに）絞って `params` を読む。`OperationDef` でないものを渡すと、サーバーの `BAD_OPERATION` になる
- **Ruby**：`lib/rustorb/ir/`（`rake ir`、チェックイン）。Python と同じく、最初に使ったときに読み込む（`CORBA` と `POA` の `const_missing`）。`obj._get_interface`、`orb.create_operation_list(op)`。`PARAM_IN` などの定数はランタイムのまま
- **.NET**：`Rustorb.Corba` の `Corba/InterfaceRepository.g.cs`（`dotnet/generate-stubs.sh`、チェックイン）。IDL の `module CORBA` はランタイムの名前空間 `Corba` に入る。`obj._get_interface()` が `IInterfaceDef` を返し、`orb.create_operation_list(IOperationDef)` が `NVList` を返す
- **共通**：ローカルなオブジェクトの `_get_interface` は `NO_IMPLEMENT`、`create_operation_list` に nil は `BAD_PARAM`。`NVList` の値は型だけ入れた `Any`。Python と同じく、サーバーが `INTF_REPOS` を返しても自分の IFR に問い合わせ直すことはしない
- **テスト**：どの言語も rustorb-ifr のデーモン（`crates/rustorb-ifr/tests/data` を読む）を立て、IFR のある／ないサーバーの Echo に対して、スタブでリポジトリを読む、`StructMember` を読んで `create_struct_tc` に渡す、`_get_interface`、`create_operation_list` で作った `NVList` で DII 呼び出し、を確かめる（`cpp/tests/test_ifr.cc` と `cpp/tests/with_ifr.py`、`cpp/classic/tests/test_ifr.cc`、`java/.../IfrTest.java`、`ruby/test/test_ifr.rb`、`dotnet/tests/Rustorb.Tests/IfrTests.cs`）。従来型の C++ は1プロセスに ORB が1つなので、IFR のないサーバーの代わりにデーモンの `Repository` 自身の `_get_interface`（`INTF_REPOS` minor 1）を確かめる

## 相互接続で確かめたこと（#307）

`interop/run-ifr-probe.sh` が確かめる（interop CI の `probes` シャード）。1つの Docker ネットワークに、`rustorb-ifr`（`crates/rustorb-ifr/tests/data` の InteropTest・ValueTest・CosNaming・IfrMapping を読む）、omniNames、ORB ごとの Echo サーバー（rustorb、omniORBpy、omniORB C++、JacORB）を、`-ORBInitRef InterfaceRepository=corbaloc::ifr:12809/InterfaceRepository` ありとなしで1つずつ立てる。

- **IFR を読む**：omniORBpy・omniORB C++・JacORB それぞれの ORB に付いている IFR のスタブ（omniORBpy は `omniORB.ir_idl`、omniORB C++ は `ENABLE_CLIENT_IR_SUPPORT` を定義して `CORBA.h`、JacORB は `org.omg.CORBA`）で、リポジトリ全体を `contents` でたどり、定義ごとに属性（型、メンバー、union のラベル、定数の値、操作の引数と例外、valuetype の基底と factory など）を出す。そのあと `lookup_id`・`lookup`・`lookup_name`・`get_primitive`・`get_canonical_typecode`・`is_a`・`describe_interface`・`describe`、書き込みの `create_struct`・`destroy`（`NO_IMPLEMENT`）を呼ぶ（`impls/{omniorbpy,omniorb-cpp,jacorb}/ifr-probe`）
- **`_get_interface`**：それらのクライアントと rustorb のクライアント（`impls/rustorb/ifr-probe`）から、4つの ORB のサーバーへ `_get_interface` を呼ぶ。クライアントに自分の IFR の初期参照がある場合とない場合の2回
- 結果は `interop/expected/ifr-probe-<impl>.txt` と比べる。3つのクライアントの出力は、下の違いを除いて同じ

### 結果

- 3つの ORB のクライアントは、rustorb-ifr の内容を同じに読めた（212 の定義、interface・valuetype・union・定数を含む）。仕様にない前提（特定のオブジェクトキーなど）を置くクライアントはなかった
- **omniORB と JacORB のサーバーも rustorb-ifr を使う**：`-ORBInitRef InterfaceRepository` を渡すと、omniORBpy・omniORB C++・JacORB のサーバーは `_interface` に rustorb-ifr の `InterfaceDef` を返した。rustorb のサーバーへの `_get_interface` も、どのクライアントからも通った。「omniORB で動いている RTC のホストに rustorb-ifr を1つ立てるだけでも使える」ことが確かめられた

### 実測した違い

| 違い | どこ | 扱い |
| --- | --- | --- |
| IFR のないサーバーの `_interface` | rustorb：`INTF_REPOS` minor 1（OMG、`0x4f4d0001`）。omniORB（C++・Python）：`INTF_REPOS` minor `0x41540027`（omniORB 独自）。JacORB：`INITIALIZE` minor 0 | 各 ORB のまま。rustorb は仕様の minor |
| サーバーが `INTF_REPOS` を返したときのクライアント | omniORBpy と omniORB C++ のクライアントは、自分の初期参照 `InterfaceRepository` に `lookup_id` を送り直してその結果を返す。自分の初期参照がなければ `NO_RESOURCES`（`0x41540033`、初期参照がない）になり、サーバーの `INTF_REPOS` は見えない。JacORB と rustorb は送り直さず、サーバーの例外をそのまま上げる | rustorb は送り直さない（#306 の決めたとおり）。必要なら #308 以降で考える |
| `dk_LocalInterface` | omniORB の IFR スタブは CORBA 3 より前のもので、`DefinitionKind` に `dk_LocalInterface`（25）がなく、`IfrMapping::Helper`（local interface）の `def_kind` は `MARSHAL`。`CORBA.LocalInterfaceDef` もない。JacORB は読める | rustorb-ifr は仕様どおり 25 を返す。omniORB のクライアントでは local interface だけ読めない |
| `long double` | omniORBpy は `long double` の TypeCode を扱えない（`BAD_TYPECODE`）。omniORB C++ は値を x87 の形で読むので仕様の binary128 の 2.5 が 0.0 になる（[long-double の調査](long-double.md) と同じ）。JacORB は `MARSHAL` | 既知の違い |
| 定数の `wchar` | omniORBpy は `wchar` を受け取れない（接続が切れて `COMM_FAILURE`。マトリクスでも既知） | 既知の違い |
| `wchar`・`wstring` を `corbaloc` 経由で | JacORB は、`corbaloc` で得た参照から始めた接続ではコードセットを取り決めず、その接続で受けた any の `wchar`・`wstring` を `BAD_PARAM` minor 23 で拒む。初期参照を（`TAG_CODE_SETS` のある）IOR で渡すと読める | JacORB 側の振る舞い。JacORB から読むときは IOR を渡すとよい（rustorb-ifr は起動時に IOR を出す） |
| `Object` の TypeCode の ID | omniORBpy は受け取った `tk_objref`（`IDL:omg.org/CORBA/Object:1.0`、名前 `Object`）を自分の `TC_Object` に置き換え、その `id()` が空文字列になる。omniORB C++ と JacORB は ID を返す | omniORBpy 側の振る舞い |
| `fixed` の値 | omniORBpy は受け取った `fixed` の末尾の 0 を落とす（`12.50` → `12.5`、TypeCode は `fixed<4,2>` のまま）。プローブは TypeCode の scale で桁をそろえて出す | omniORBpy 側の振る舞い |

ほかの ORB の IFR サーバーに rustorb のクライアントからつなぐ試験は入れていない。マトリクスのイメージ（omniORB 4.3.4、JacORB 3.9）には、ほかの ORB の IFR サーバーを入れていないためである。

## IFR から IDL への書き戻し（rustorb-ifr2idl）

rustorb-idl のパッケージに入れるコマンド。

```
rustorb-ifr2idl [オプション] SOURCE...
  SOURCE            IFR の URL（corbaloc:、IOR:）か、.ifr.json ファイル
  -o DIR            出力先。既定は最上位の module ごとに1ファイル
  --single FILE     1つのファイルに出す
  --id ID           この定義と、それが依存する定義だけを出す（複数可）
  --module NAME     この module だけ（複数可）
  -b BACKEND ...    書いた IDL をそのまま rustorb-idl の backend に渡す
```

- IFR の URL を読むには CORBA のクライアントが要る。rustorb の Python パッケージを使い、`pip install rustorb-idl[ifr]` で入るオプションの依存にする。`.ifr.json` だけを読むなら ORB は要らない
- 中では、IFR をたどってデータファイルと同じモデルを作り、そこから IDL を書く。つまり「IFR → モデル」と「モデル → IDL」の2段で、後段は ORB なしでテストできる
- リポジトリ ID が既定の形（`IDL:スコープ名:1.0`）でないものは、`#pragma prefix`・`#pragma ID`・`#pragma version` で再現する
- 再帰する型や相互に参照する interface には前方宣言を出す

### 書き戻しで失われるもの

| 失われるもの | 理由 |
| --- | --- |
| コメント | IFR に入らない |
| `#include` の構成、ファイルの分け方 | IFR はスコープの木だけを持つ。出力は module 単位に分け直す |
| アノテーション（`@key` など） | IFR に置き場がない |
| マクロ、`#ifdef` | 前処理のあとの定義だけが入る |
| 定数式（`const long N = M * 2;`） | 値だけが入る |
| 型の書き方の一部 | 意味が同じなら区別しない（例：`typedef` を挟まない無名の `sequence` のメンバーは、そのまま無名で出す） |

IDL → `-bifr` → 書き戻し → `-bifr` で、同じデータファイルになることをテストで確かめる（意味が保たれることの確認）。

### 複数のホストの食い違い

複数の SOURCE を読んだら、リポジトリ ID ごとに定義を比べる。

- 同じ ID で構造が同じなら1つにまとめる
- 同じ ID で構造が違えば**食い違い**として、ID、どの SOURCE どうしか、違っている箇所（メンバーの型、操作の引数など）を出し、0 以外で終了する。IDL は書かない
- 同じスコープ名で ID が違うもの（版が `1.0` と `1.1` など）も、1つの IDL に並べられないので食い違いとして出す
- 片方にしかない定義は食い違いではない。合わせて出す

どちらかを優先して先に進むオプション（`--prefer SOURCE`）は、必要になってから足す。

### 実装で決めたこと（#309）

rustorb-idl の `python/rustorb_idl/ifr2idl.py`。使い方と出力の詳細は rustorb-idl の [docs/ifr2idl.md](https://github.com/rustorb/rustorb-idl/blob/main/docs/ifr2idl.md)。

- **出力先**：`-o DIR` は最上位の module ごとに `<module>.idl`（module の外の定義は `_GlobalIDL.idl`）、`--single FILE` は1ファイル、どちらもなければ標準出力。上の案の「既定は module ごと」は `-o` を付けたときの既定にした
- **IFR の読み方**：`contents(dk_all, true)` でたどり、定義ごとに `describe` を1回（属性は `ExtAttributeDef::describe_attribute`、valuetype は `ExtValueDef::describe_ext_value`。Ext でない IFR なら例外の一覧は空）。型は TypeCode から作る（ID のある TypeCode は `{"ref": ID}`）。union の `default` はラベルが octet の 0 のもの。ORB への引数は `--orb-arg=-ORB...`
- **並べ方**：元の順を保ち、使う定義が後ろにあるときだけ前に出す（module は開き直す）。interface・valuetype への参照と、sequence を通した struct・union への参照は前方宣言で足りるものとして扱う
- **`-o` のファイル**：定義そのものが要るファイルは先頭で、interface・valuetype の参照だけのファイルは前方宣言を書いてファイルの最後で `#include` する。どのファイルからでも単独で通る。互いの定義そのものが要る module は1つのファイルにまとめる
- **リポジトリ ID**：最上位の module（module の外の定義はその定義）の ID から `#pragma prefix`、それ以外は `#pragma version`（版だけ違う）か `#pragma ID`。prefix は module の中では使わない（中で変えたときの ID の決まり方に頼らない）
- **名前**：その場所で同じものを指す一番短い名前（基底の interface から見える名前も考える）。idl_parser は value box の型の `::` で始まる名前を読めないので、絶対名は最後の手段にした
- **食い違い**：比べるのは `file` を除いた構造。interface・valuetype・struct などの `contents` の並び順は比べない（IFR の実装で順が違っても同じとみなす）。struct のメンバーや引数の順は比べる。module もスコープ名と ID が合わなければ食い違い
- **往復**：golden の IDL（IfrMapping・CosNaming・InteropTest・ValueTest）は `--single` で `file` を除いて同じデータファイルに戻る。並べ替えが要るものと `-o` は、定義の集合が同じになる（最上位の module の順は変わりうる）
- **稼働中の IFR**：rustorb-idl の CI（rustorb の main に対するジョブ）で、rustorb のネイティブモジュールと `rustorb-ifr` をビルドし、golden のデータファイルを読ませた `rustorb-ifr` から読んだものがファイルから読んだものと同じになることを確かめる

## テスト

- **rustorb-idl**：`-bifr` の golden、書き戻しの往復、食い違いの検出
- **rustorb-ifr**：データファイルの読み込みと検証、プロセス内で IIOP 越しに全インターフェースを読むテスト
- **相互接続（#307）**：マトリクスにすでにいる ORB（omniORB C++、omniORBpy、JacORB）のクライアントで rustorb-ifr を読み、結果を `expected/` と比べる。それらのクライアントから rustorb のサーバーへ `_get_interface()` を呼ぶ。合わせた挙動は実測だけを根拠にする（既存 ORB のソースは読まない）

## 進める順番

| 順 | issue | 内容 | 場所 |
| --- | --- | --- | --- |
| 1 | [#302](https://github.com/rustorb/rustorb/issues/302) | この設計 | rustorb |
| 2 | [#303](https://github.com/rustorb/rustorb/issues/303) | `-bifr` とデータファイルの形式 | rustorb-idl |
| 3 | [#304](https://github.com/rustorb/rustorb/issues/304) | `rustorb-ifr` クレート（モデル、読み込み、サーバント、クライアント） | rustorb |
| 4 | [#305](https://github.com/rustorb/rustorb/issues/305) | デーモンと初期参照 | rustorb |
| 5 | [#306](https://github.com/rustorb/rustorb/issues/306) | コアの `_interface`・`get_interface`・`create_operation_list` | rustorb |
| 6 | [#307](https://github.com/rustorb/rustorb/issues/307) | 他の ORB との相互接続テスト | rustorb |
| 7 | [#308](https://github.com/rustorb/rustorb/issues/308) | Python の IFR スタブと `_get_interface` | rustorb |
| 8 | [#309](https://github.com/rustorb/rustorb/issues/309) | `rustorb-ifr2idl`（書き戻し、統合、食い違いの検出） | rustorb-idl |
| 9 | [#310](https://github.com/rustorb/rustorb/issues/310) | C++・Java・Ruby・.NET の `_get_interface` と IFR スタブ | rustorb、rustorb-idl |
| 10 | [#311](https://github.com/rustorb/rustorb/issues/311) | リリース、ドキュメントサイト、複数ホストの例 | 各リポジトリ |

2 と 3 は、データファイルの形式がこの文書で固まれば並行して進められる。8 は 7 の Python クライアントを使う。4 までで「IFR を立てて他の ORB のツールから読む」ことができ、8 までで最初の想定の使い方が通る。

## 決めたこと

2026-12-07、ysuga。

| | 決定 | メモ |
| --- | --- | --- |
| データファイルの形式 | JSON（`*.ifr.json`） | IFR の中身をどう用意するかは実装に任されていて（仕様 14.3 Implementation Dependencies）、ファイルの形式は仕様の対象ではない |
| デーモンの既定のポート | rustorb で1つ決め、`-start PORT` と `-ORBendPoint` で変えられるようにする。番号は **12809**（Naming の 2809 に 10000 を足したもの。IANA に割り当てがないことを #305 で確認） | あとから変えてよい。下の「ほかの実装の既定のポート」 |
| 書き込みの操作の答え | `NO_IMPLEMENT` | |
| 言語の範囲 | Rust、Python、C++、Java、Ruby、.NET（C#）をそろえる。Rust と Python が先（#308）、残りは #310 | OpenRTM で使うため。C は需要を見て決める |

### ほかの実装の既定のポート

公開されている説明書で調べた範囲では、IFR に決まったポートを持つ実装は見つからなかった。CORBA の仕様にも IFR のポートの定めはない（`corbaloc` の既定の 2809 は Naming などの初期参照を引くためのもの）。

| 実装 | 説明書にある起動のしかた | 既定のポート |
| --- | --- | --- |
| MICO（`ird`） | `ird -ORBIIOPAddr inet:<host>:8888` のように必ずアドレスを渡し、クライアントは `-ORBIfaceRepoAddr` で同じアドレスを指す | なし（8888 は例） |
| ORBacus（`irserv`） | `irserv --ior > IntRep.ref` で IOR をファイルに書き、クライアントは `-ORBrepository` でその IOR を渡す | 説明書には見当たらない |
| TAO | オプションの説明書は Naming（10013）・Trading（10016）・Implementation Repository（10018）の既定のポートを挙げるが、Interface Repository は挙げていない | 説明書には見当たらない |
| JacORB、omniORB | 読めた範囲の説明書では確認できなかった | 不明 |

つまり他の実装は「IOR を渡す」か「アドレスを毎回指定する」のどちらかで、そろえる相手がない。rustorb では各ホストで同じ番号になるほうが統合する側が楽なので、既定を1つ持つ。

12809 は IANA の Service Name and Transport Protocol Port Number Registry で TCP・UDP とも割り当てがない（#305 で確認。iana.org はこの環境から直接引けなかったため、登録簿を写した npm の `port-numbers` 8.0.42（2026-11-25 更新）で、12800〜12820 に登録が1つもないことを見た）。12809 は登録のない User Port（1024〜49151）なので、ほかのソフトが勝手に使っている可能性はあり、そのときは `-start PORT` で変える。

## リスク

- IFR の IDL は `module CORBA` の中にあり、rustorb-idl の `-brust`・`-bpython` がそのまま通るかは試していない。通らない箇所は生成器で直すか、idl_parser の側に報告する
- 他の ORB の IFR クライアントが、仕様にない前提（特定のオブジェクトキーや、`Ext*` でない型）を置いているかもしれない。#307 で実測して合わせる
- 定義の数だけオブジェクト参照ができるが、サーバントは要求のたびに引くだけなので、メモリは定義の木の大きさで決まる

## 参考

- CORBA 3.4 Part 1（Interfaces）14 章 The Interface Repository、14.8 IDL for Interface Repository
- CORBA 3.3 の機械可読な IDL：`CORBA_InterfaceRepository.idl`（ptc/12-01-13）
- [corba-compliance.md](corba-compliance.md)、[orb-operations.md](orb-operations.md)、[dii-dsi.md](dii-dsi.md)、[rust-mapping.md](rust-mapping.md)
