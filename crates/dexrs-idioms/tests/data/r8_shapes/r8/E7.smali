.class public final enum Lr8/E7;
.super Ljava/lang/Enum;

.field public static final enum A:Lr8/E7;

.field private static final synthetic c:[Lr8/E7;

.method static constructor <clinit>()V
    .registers 4
    new-instance v0, Lr8/E7;
    const-string v1, "A"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lr8/E7;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/E7;->A:Lr8/E7;
    new-instance v3, Lr8/E7;
    const-string v1, "B"
    const/4 v2, 0x1
    invoke-direct {v3, v1, v2}, Lr8/E7;-><init>(Ljava/lang/String;I)V
    filled-new-array {v0, v3}, [Lr8/E7;
    move-result-object v1
    sput-object v1, Lr8/E7;->c:[Lr8/E7;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method
