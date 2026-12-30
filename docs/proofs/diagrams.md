```plantuml
@startuml
title One sync, from the phone to every other device
skinparam shadowing false
skinparam roundcorner 10
skinparam sequenceMessageAlign center
autonumber

actor "Writer" as user
participant "Orbit app" as app #LightSkyBlue
participant "Sync API" as api #Khaki
participant "Merge service" as merge #PaleGreen
database "Store" as store #Wheat
queue "Push channel" as push #Plum

user -> app : edit a note offline
activate app
app -> app : queue the change
user -> app : connection returns
app -> api : POST /notes (fields + base version)
activate api
api -> merge : merge(note, base version)
activate merge
merge -> store : read current version
store --> merge : version 41
alt no conflict
  merge -> store : write version 42
  merge --> api : merged
else both sides changed the same field
  merge -> store : keep the loser in history
  merge -> store : write version 42 (latest clock wins)
  merge --> api : merged, conflict noted
  note right of merge
    Fields are merged one by one,
    so an edit to another field is never lost.
  end note
end
deactivate merge
api -> push : notify other devices
api --> app : 201 Created (version 42)
deactivate api
push ->> app : note changed on another device
app --> user : the note is up to date
deactivate app
@enduml

```

```plantuml
@startuml
abstract class Shape {
  +area(): double
  #name: String
}
interface Drawable <<ui>>
class Circle { -radius: double }
class Square { -side: double }
Shape <|-- Circle
Shape <|-- Square
Drawable <|.. Shape
Circle "1" *-- "many" Point : contains
note right of Circle : Tiếng Việt có dấu
package "Kho dữ liệu" {
  class Repo
  class Cache
  Repo --> Cache
}
Shape ..> Repo : lưu
@enduml
```

```plantuml
@startuml
[*] --> Draft
Draft --> Review : submit
state Review {
  [*] --> Waiting
  Waiting --> Checked
}
Review --> Done : ok
Review --> Draft : reject
Done --> [*]
@enduml
```

```plantuml
@startuml
start
:Đọc file;
if (Có lỗi?) then (có)
  :Báo lỗi;
  stop
else (không)
  :Hiển thị;
endif
fork
  :A;
fork again
  :B;
end fork
stop
@enduml
```

```plantuml
@startuml
left to right direction
actor "Khách" as c
rectangle "Hệ thống" {
  usecase "Đặt hàng" as U1
  usecase "Thanh toán" as U2
  U1 ..> U2 : <<include>>
}
c --> U1
@enduml
```

```plantuml
@startuml
component [Web] as w
database DB
cloud Internet
node Server {
  component API
}
Internet --> w
w --> API : HTTPS
API --> DB
@enduml
```

```plantuml
@startmindmap
* Euklid
** Editor
** Preview
*** Markdown
** Terminal
@endmindmap
```

```mermaid
flowchart TD
    A[Device] -->|push changes| B[Sync API]
    B --> C{Merge per field?}
    C -->|yes| D[(Store)]
    C -->|no| E((Từ chối))
    subgraph Cloud
      B
      C
    end
```

```mermaid
sequenceDiagram
    autonumber
    participant A as Người viết
    participant B as Máy chủ
    A->>+B: Gửi ghi chú
    alt không xung đột
      B-->>A: Đã lưu
    else xung đột
      B-->>-A: Gộp lại
    end
    Note over A,B: Mọi thiết bị giống nhau
```

```mermaid
classDiagram
    Animal <|-- Duck
    Animal : +int age
    Animal: +isMammal()
    class Duck{ +String beakColor
      +swim() }
```

```mermaid
stateDiagram-v2
    [*] --> Still
    Still --> Moving
    Moving --> Crash
    Crash --> [*]
```

```mermaid
erDiagram
    CUSTOMER ||--o{ ORDER : places
    ORDER ||--|{ LINE_ITEM : contains
    CUSTOMER { string name
      string email }
```

```mermaid
gantt
    title Kế hoạch
    dateFormat YYYY-MM-DD
    section Port
    Editor :a1, 2026-12-30, 10d
    Terminal :after a1, 5d
```

```mermaid
pie title Thời gian
    "Editor" : 45
    "Preview" : 35
    "Terminal" : 20
```

```mermaid
mindmap
  root((Euklid))
    Editor
      Scintilla
    Preview
      Markdown
      PDF
```

```mermaid
gitGraph
   commit
   branch dev
   checkout dev
   commit
   checkout main
   merge dev
```

```math
\mathbb{E}[T] = \sum_{n=0}^{N-1} p^{n+1}\, b\, 2^n \left(1 + \frac{\varepsilon}{2}\right) = \frac{p\, b \left(1 + \frac{\varepsilon}{2}\right)\left(1 - (2p)^N\right)}{1 - 2p}
```

```math
m = \begin{cases} a & \text{if } b = v \\ b & \text{if } a = v \\ \operatorname{latest}(a, b) & \text{otherwise} \end{cases}
```

```math
\int_0^1 x^2 \,\mathrm{d}x = \frac{1}{3}\qquad \sqrt[3]{x^2+y^2}\qquad \begin{pmatrix} a & b \\ c & d \end{pmatrix}^{-1}\qquad \ce{2H2 + O2 -> 2H2O}
```
