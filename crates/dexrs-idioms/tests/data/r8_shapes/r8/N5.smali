.class public final enum Lr8/N5;
.super Ljava/lang/Enum;

# The $ENTRIES shape through a callee that does more with the array than keep it (r8/EB.a
# sorts it): values() is a copy, so the array cannot be replaced by it.

.field public static final enum ONE:Lr8/N5;
.field private static final synthetic a:[Lr8/N5;
.field private static final synthetic b:Lr8/EL;

.method static constructor <clinit>()V
    .registers 3
    new-instance v0, Lr8/N5;
    const-string v1, "ONE"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lr8/N5;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/N5;->ONE:Lr8/N5;
    invoke-static {}, Lr8/N5;->c()[Lr8/N5;
    move-result-object v0
    sput-object v0, Lr8/N5;->a:[Lr8/N5;
    invoke-static {v0}, Lr8/EB;->a([Ljava/lang/Enum;)Lr8/EL;
    move-result-object v0
    sput-object v0, Lr8/N5;->b:Lr8/EL;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method private static final synthetic c()[Lr8/N5;
    .registers 1
    sget-object v0, Lr8/N5;->ONE:Lr8/N5;
    filled-new-array {v0}, [Lr8/N5;
    move-result-object v0
    return-object v0
.end method
