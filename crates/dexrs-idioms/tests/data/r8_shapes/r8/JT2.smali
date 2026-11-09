.class public final enum Lr8/JT2;
.super Ljava/lang/Enum;

# A hoisted argument value (Integer.TYPE in v1) that <clinit> also stores after the
# constants: it cannot leave with them, so the enum is refused.

.field public static final enum A:Lr8/JT2;
.field private static final synthetic b:[Lr8/JT2;
.field public static t:Ljava/lang/Class;
.field private final c:Ljava/lang/Class;

.method static constructor <clinit>()V
    .registers 5
    sget-object v1, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    new-instance v0, Lr8/JT2;
    const-string v2, "A"
    const/4 v3, 0x0
    invoke-direct {v0, v2, v3, v1}, Lr8/JT2;-><init>(Ljava/lang/String;ILjava/lang/Class;)V
    sput-object v0, Lr8/JT2;->A:Lr8/JT2;
    const/4 v2, 0x1
    new-array v2, v2, [Lr8/JT2;
    aput-object v0, v2, v3
    sput-object v2, Lr8/JT2;->b:[Lr8/JT2;
    sput-object v1, Lr8/JT2;->t:Ljava/lang/Class;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;ILjava/lang/Class;)V
    .registers 4
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    iput-object p3, p0, Lr8/JT2;->c:Ljava/lang/Class;
    return-void
.end method

.method public static values()[Lr8/JT2;
    .registers 1
    sget-object v0, Lr8/JT2;->b:[Lr8/JT2;
    invoke-virtual {v0}, [Lr8/JT2;->clone()Ljava/lang/Object;
    move-result-object v0
    check-cast v0, [Lr8/JT2;
    return-object v0
.end method
