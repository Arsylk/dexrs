# A Field held in a static (DEOBF 4.3): every store of F is its <clinit> prefix's, so the
# write through it resolves to Cfg.A.
.class public final Lh/Cfg;
.super Ljava/lang/Object;

.field static final F:Ljava/lang/reflect/Field;
.field static A:I
.field static B:I

.method static constructor <clinit>()V
    .registers 2
    const-class v0, Lh/Cfg;
    const-string v1, "A"
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    sput-object v0, Lh/Cfg;->F:Ljava/lang/reflect/Field;
    const/4 v1, 0x1
    sput v1, Lh/Cfg;->A:I
    const/4 v1, 0x2
    sput v1, Lh/Cfg;->B:I
    return-void
.end method

.method public static poke()V
    .registers 3
    sget-object v0, Lh/Cfg;->F:Ljava/lang/reflect/Field;
    const/4 v1, 0x0
    const/16 v2, 0x9
    invoke-virtual {v0, v1, v2}, Ljava/lang/reflect/Field;->setInt(Ljava/lang/Object;I)V
    return-void
.end method
