# 实验一：获取任务信息

## 实验总结

实现了 `sys_trace`（ID 410）系统调用：支持读取、写入当前任务地址处的单字节数据，以及查询当前任务对指定系统调用的调用次数；在 `syscall` 入口累计每次调用，使本次 `trace` 调用也计入统计；在任务管理器中为每个任务维护计数数组。官方检查器测例全部通过。

## 简答题

### 1. U 态运行三个 bad 测例的出错行为

在本地运行 `BASE=2` 的 `ch2b_bad_*` 测例时观察到：

- `ch2b_bad_address`：用户态程序向地址 `0x0` 写入，触发存储错误（StoreFault/StorePageFault）。内核输出 `[kernel] PageFault in application, bad addr = 0x0, bad instruction = 0x804003a4, kernel killed it.`，随后终止该应用并继续调度其他任务。
- `ch2b_bad_instructions`：用户态程序执行 `sret`。`sret` 是 S 态指令，在 U 态执行会触发非法指令异常；内核输出 `[kernel] IllegalInstruction in application, kernel killed it.`。
- `ch2b_bad_register`：用户态程序执行 `csrr sstatus` 读取 S 态 CSR，同样触发非法指令异常；内核输出 `[kernel] IllegalInstruction in application, kernel killed it.`。

使用的 SBI 为仓库提供的 **RustSBI 0.4.1**。

### 2. `trap.S` 中 `__alltraps` 与 `__restore` 分析

1. **L40 刚进入 `__restore` 时的 `sp` 及两种使用情景**  
   此时 `sp` 指向当前任务内核栈上的 `TrapContext` 首地址（`__alltraps` 已在 kernel stack 上分配 `34*8` 字节并保存现场，`sp` 正指向该结构）。两种使用情景是：
   - 从陷阱返回：`__alltraps` 保存现场并调用 `trap_handler`，处理完成后由 `__restore` 恢复现场并返回用户态。
   - 新任务首次运行：`init_app_cx` 预先在 kernel stack 上构造 `TrapContext`，`TaskContext::goto_restore` 将 `ra` 设为 `__restore`、`sp` 设为该上下文，任务第一次被切入时从 `__restore` 进入用户态。

2. **L43-L48 特殊处理的寄存器及其意义**  
   这三行分别从 `TrapContext` 中恢复 `sstatus`、`sepc` 和用户栈指针，并写入对应 CSR：
   - `sstatus`：其中的 SPP 位决定 `sret` 之后回到 S 态还是 U 态，此处为 U 态；SPIE 位决定 `sret` 后是否开启中断。
   - `sepc`：保存返回用户态后要执行的用户程序计数器（PC）。
   - `sscratch`：保存用户栈指针，供下一次从 U 态陷入 S 态时通过 `csrrw sp, sscratch, sp` 快速切换到内核栈，同时保存用户栈指针。

3. **L50-L56 为何跳过 `x2` 和 `x4`**  
   - `x2` 是 `sp`。此时 `sp` 仍指向内核栈，不能直接用 `TrapContext` 中的用户 sp 覆盖；用户 sp 会在 L60 通过 `sscratch` 交换回来。
   - `x4` 是 `tp`，本实验中用户程序不使用该寄存器，内核也没有依赖用户态 `tp` 的语义，因此跳过恢复。
   - 另外 `x0` 是硬连线零寄存器，无需恢复。

4. **L60 执行后 `sp` 和 `sscratch` 的值**  
   L60 执行 `csrrw sp, sscratch, sp` 后：
   - `sp` 变为用户栈指针（原 `sscratch` 中的值）。
   - `sscratch` 变为内核栈指针（当前 `sp`，即释放 `TrapContext` 后的内核栈位置）。

5. **`__restore` 中发生状态切换的指令**  
   状态切换发生在 L61 的 `sret` 指令。`sret` 会依据 `sstatus.SPP` 决定返回特权级（此处 SPP 为 U，因此进入 U 态），把 `sepc` 装入 PC，并根据 `sstatus.SPIE` 更新 `sstatus.SIE`，所以执行后会进入用户态。

6. **L13 执行后 `sp` 和 `sscratch` 的值**  
   L13 执行 `csrrw sp, sscratch, sp` 后：
   - `sp` 变为内核栈指针（原 `sscratch` 中的值）。
   - `sscratch` 变为用户栈指针（陷入前的 `sp`）。
   
   这样后续代码才能在 kernel stack 上保存 `TrapContext`，同时保留用户栈指针供返回时恢复。

7. **从 U 态进入 S 态的指令**  
   用户程序通过 `ecall` 指令发起系统调用时，处于 U 态，触发环境调用异常，硬件转入 S 态并跳转到 `stvec` 指向的 `__alltraps`。更一般地，异常和中断也会使处理器从 U 态进入 S 态；`sret` 则是相反方向（S 态返回 U 态）的指令。

## 荣誉准则

1. 在完成本次实验的过程（含此前学习的过程）中，我未与其他人就与本次实验相关的内容进行交流。
2. 除课程提供的 rCore-Tutorial-Guide、rCore-Tutorial-Book-v3、仓库自带的测试用例与检查器、Rust 官方文档之外，我在代码实现和报告整理过程中使用了 AI 编程助手（DeepSeek Harness）辅助分析、生成实现和文档。除上述内容外，我没有参考其他资料。
3. 我独立完成了本次实验除以上方面之外的所有工作，包括代码与文档。我清楚地知道，从以上方面获得的信息在一定程度上降低了实验难度，可能会影响起评分。
4. 我从未使用过他人的代码，不管是原封不动地复制，还是经过了某些等价转换。我未曾也不会向他人（含此后各届同学）复制或公开我的实验代码，我有义务妥善保管好它们。我提交至本实验的评测系统的代码，均无意于破坏或妨碍任何计算机系统的正常运转。我清楚地知道，以上情况均为本课程纪律所禁止，若违反，对应的实验成绩将按“-100”分计。
