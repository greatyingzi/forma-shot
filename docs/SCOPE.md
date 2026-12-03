# forma-shot · 通用引擎规格 (v0.2)

> 这是一台**引擎**，不是一部片子的功能清单。它把「任意布景 + 任意骨骼角色 + 任意动作
> + 任意机位」编译成结构正确的白模控制视频。所有具体场景（站台、房间、街道、背影、
> 追车）都只是**引擎的输入实例**，不允许出现在引擎代码里。

---

## 0. 通用性契约（违反即缺陷）

引擎必须满足以下不变量，任何一条破了都算 bug，不是“还没做”：

1. **零场景常量**：代码里不得出现具体场景名、角色名、坐标、机位数字。全部来自项目文件与资产。
2. **单位与朝向固定**：米制、+Z 上；glTF 的 Y-up 在导入层归一化，后续所有层只见 Z-up。
3. **数量无关**：任意布景、任意角色数（0..N）、任意镜头数、任意时长、任意分辨率。
4. **布景不假设单层地面**：站台/楼梯/车内/多层次空间都必须靠**向下射线取地面**，
   不允许用一个全局 floor_z。
5. **角色不假设同源**：Mixamo / CC0 / 自建 glTF 均可，靠“动作名 + 步幅实测”适配，
   不绑定具体骨骼命名（缺失时降级为手动指定）。
6. **失败要响**：不满足约束（角色悬空、穿模、出画、通道错位）必须**报错中止**，
   不允许“看起来还行”地继续出片。

---

## 1. 引擎内核：六个概念

| 概念 | 职责 | 数据来源 |
|---|---|---|
| **Stage（布景）** | 几何 + 可采样地面场 + 可行走区域 + 碰撞体 | 任意 GLB + `setmeta` |
| **Performer（表演者）** | 骨骼资产 + 动作剪辑库 + 控制器（走/停/看/做） | rigged glTF |
| **Camera（机位）** | 关键帧或解算器（构图约束驱动） | project.json |
| **Timeline（时间线）** | 多轨：变换轨 / 剪辑轨 / 事件轨；任意长度 | project.json |
| **Pass（通道）** | 一次渲染的一种输出：clay / depth / normal / mask / canny | pass 插件 |
| **Backend（后端）** | 真正画图的实现：blender-eevee / cpu-raster / (未来 godot、three) | backend 插件 |

外加两个支撑件：

- **Validator（校验器）**：预飞检查，输出结构化报告（不是打印一堆警告）。
- **Encoder / Packer**：帧序列 → mp4；或多通道 → 下游 T2V 控制包。

---

## 2. 项目文件（唯一入口）

```jsonc
{
  "project": "station_oranges",
  "stage":   { "file": "sets/station.glb" },
  "cast": [
    { "id": "father", "file": "actors/soldier.glb", "albedo": 0.97,
      "controller": { "type": "path", "points": [[5.7,1.45],[2.5,1.45]],
                      "clip": "Walk", "speed": "match-clip" } },
    { "id": "child",  "file": "actors/cesium.glb", "albedo": 0.97,
      "controller": { "type": "idle", "at": [1.2,1.66], "clip": "Anim_0" } }
  ],
  "camera": [
    { "t": 0.0, "pos": [10.4,3.30,3.05], "target": [4.2,1.20,1.90], "lens": 40 },
    { "t": 4.0, "pos": [9.5,3.20,3.01],  "target": [3.2,1.20,1.90], "lens": 40 }
  ],
  "timeline": { "fps": 24, "duration": 4.0 },
  "passes":   [{ "type": "clay", "size": [1280,720], "samples": 24 },
               { "type": "depth" }],
  "backend":  { "type": "blender-eevee" },
  "outputs":  [{ "type": "mp4", "passes": ["clay"], "file": "out/clay.mp4" }]
}
```

**“speed”: “match-clip”** 是引擎级约定：速度由该剪辑的实测步幅/周期反推，禁止手填。
这是“脚不打滑”的唯一解，也是通用性的试纸——换任何角色/剪辑都自动成立。

---

## 3. 扩展点（引擎 vs 实例的边界）

| 扩展点 | 注册方式 | 现有实现 | 可替换性 |
|---|---|---|---|
| Backend | `backend.type` | `blender-eevee`、`cpu-raster` | 未来加 godot / three / unreal |
| Pass | `passes[].type` | clay / depth / mask（normal、canny 待补） | 加通道不改内核 |
| Controller | `cast[].controller.type` | `path`（直线/折线）、`idle`；待补 `beat`、`lookAt` | 加行为不改内核 |
| Validator | 内置清单 + 可插 | 悬空、穿模、出画、脚滑、通道对齐 | 加检查不改内核 |
| Importer | 文件扩展名 | GLB（glTF 2.0） | 未来 FBX / USD |
| Packer | `outputs[].type` | mp4 / 帧序列 | 未来控制包 tar、dataset 格式 |

判据：**新增一个场景/角色/动作/通道，只写 JSON 或插件，不改内核代码。**

---

## 4. 已落地的通用原语（今天验证）

| 原语 | 命令 | 作用 | 验证 |
|---|---|---|---|
| 布景元数据 | `forma-shot setmeta <set.glb>` | 包围盒、水平面统计、三角形数 | 站台/影院/人形 三个不同 GLB 均正确 |
| 地面采样 | `forma-shot ground <set.glb> x y [fromZ]` | **向下射线**取可站立面 | 站台台面 1.000、轨道 -0.000、对侧摊位 1.451；影院地面 0.006 |
| 步幅实测 | `tools/measure_stride.py` | 从骨骼动画测步幅/周期 → 速度 | Soldier Walk：0.836 m / 1.033 s = 0.809 m/s |

这三条是“通用”的地基：**布景不假设、地面不假设、动作不假设**。

---

## 5. 里程碑（按引擎能力切，不按片子切）

| 阶段 | 能力 | 验收（引擎级，不是片子级） |
|---|---|---|
| **E0 内核** | 项目文件 → Stage/Performer/Camera/Timeline → Pass → Backend → Encoder | 同一份代码，改 JSON 跑通 **3 个互不相关场景**（室内、街道、站台）× 2 种角色配置 |
| **E1 有效性** | grounding / walkway / 脚滑 / 出画 四类校验 | 故意制造悬空、穿模、脚滑、切头，**四种都必须报错中止**并给出定位 |
| **E2 控制** | normal / mask / canny 通道 + 控制包 | 一条命令产出 rgb+depth+canny 三件套 + 元数据，下游可直接读 |
| **E3 扩展** | 插件注册表 + 第二个 backend + 文档 | 新增一个 pass 和一种 controller 不改内核；cpu-raster 后端通过同一套验收 |

**不做**：建模、材质、角色绑定与动画制作、成片光追画质、剪辑软件级时间线、绑定某个具体 T2V 的 API。

---

## 6. 引擎自检（每次提交都跑）

```
forma-shot selfcheck
  1. 扫描源码：不得出现站点/角色专有常量（黑名单词表）
  2. 对 3 个示例布景跑 setmeta + ground，断言地面值符合预期
  3. 对 2 个示例角色跑 stride 测量，断言速度在 0.3–3.0 m/s
  4. 渲染 1 帧 × 3 通道，断言三者尺寸一致、非全黑
```

自检通过 = “引擎仍然通用”；自检失败 = 有人把某个场景焊死进内核了。
