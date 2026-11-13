# A Field static also stored outside <clinit>: not a holder, so the write through it is
# unresolved (every field, rule (a)).
.class public final Lh/Cfg2;
.super Ljava/lang/Object;

.field static F:Ljava/lang/reflect/Field;
.field static C:I

.method static constructor <clinit>()V
    .registers 2
    const-class v0, Lh/Cfg2;
    const-string v1, "C"
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    sput-object v0, Lh/Cfg2;->F:Ljava/lang/reflect/Field;
    const/4 v1, 0x5
    sput v1, Lh/Cfg2;->C:I
    return-void
.end method

.method public static reset(Ljava/lang/reflect/Field;)V
    .registers 1
    sput-object p0, Lh/Cfg2;->F:Ljava/lang/reflect/Field;
    return-void
.end method

.method public static poke()V
    .registers 3
    sget-object v0, Lh/Cfg2;->F:Ljava/lang/reflect/Field;
    const/4 v1, 0x0
    const/16 v2, 0x9
    invoke-virtual {v0, v1, v2}, Ljava/lang/reflect/Field;->setInt(Ljava/lang/Object;I)V
    return-void
.end method
