# Bootstrap methods referenced by the invoke-custom call sites in Opcodes.
.class public final Lfx/smali/opcodes/Bootstrap;
.super Ljava/lang/Object;
.source "Bootstrap.smali"

.method private constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

# Every extra-argument kind a call site can carry: int, long, float, double, string, type,
# method type and method handle.
.method public static bsm(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;IJFDLjava/lang/String;Ljava/lang/Class;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;)Ljava/lang/invoke/CallSite;
    .registers 14
    const/4 v0, 0x0
    return-object v0
.end method

.method public static simple(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;
    .registers 4
    const/4 v0, 0x0
    return-object v0
.end method
