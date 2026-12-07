.class public final enum Lr8/E10;
.super Ljava/lang/Enum;

.field public static final enum ONE:Lr8/E10;

.field public static final enum TWO:Lr8/E10;

.field private static final synthetic b:[Lr8/E10;

.method static constructor <clinit>()V
    .registers 5
    new-instance v0, Lr8/E10;
    const-string v1, "ONE"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lr8/E10;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/E10;->ONE:Lr8/E10;
    new-instance v3, Lr8/E10;
    const-string v1, "TWO"
    const/4 v2, 0x1
    invoke-direct {v3, v1, v2}, Lr8/E10;-><init>(Ljava/lang/String;I)V
    sput-object v3, Lr8/E10;->TWO:Lr8/E10;
    filled-new-array {v0, v3}, [Lr8/E10;
    move-result-object v1
    sput-object v1, Lr8/E10;->b:[Lr8/E10;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    const/4 p2, 0x0
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method
