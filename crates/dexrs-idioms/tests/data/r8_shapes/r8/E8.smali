.class public final enum Lr8/E8;
.super Ljava/lang/Enum;

.field public static final enum ONLY:Lr8/E8;

.field private static final synthetic b:[Lr8/E8;

.method static constructor <clinit>()V
    .registers 4
    new-instance v0, Lr8/E8;
    const-string v1, "ONLY"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lr8/E8;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/E8;->ONLY:Lr8/E8;
    const/4 v1, 0x1
    new-array v1, v1, [Lr8/E8;
    aput-object v0, v1, v2
    sput-object v1, Lr8/E8;->b:[Lr8/E8;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    const/4 p2, 0x0
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method
