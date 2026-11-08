.class public final enum Lr8/E1;
.super Ljava/lang/Enum;

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lr8/E1;",
        ">;"
    }
.end annotation

.field public static final enum ALPHA:Lr8/E1;

.field public static final enum ZED:Lr8/E1;

.field private static final synthetic a:[Lr8/E1;

.method static constructor <clinit>()V
    .registers 6
    new-instance v0, Lr8/E1;
    const-string v1, "ZED"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lr8/E1;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/E1;->ZED:Lr8/E1;
    new-instance v1, Lr8/E1;
    const-string v3, "ALPHA"
    const/4 v4, 0x1
    invoke-direct {v1, v3, v4}, Lr8/E1;-><init>(Ljava/lang/String;I)V
    sput-object v1, Lr8/E1;->ALPHA:Lr8/E1;
    const/4 v3, 0x2
    new-array v3, v3, [Lr8/E1;
    aput-object v0, v3, v2
    aput-object v1, v3, v4
    sput-object v3, Lr8/E1;->a:[Lr8/E1;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public static b()[Lr8/E1;
    .registers 1
    sget-object v0, Lr8/E1;->a:[Lr8/E1;
    invoke-virtual {v0}, [Ljava/lang/Object;->clone()Ljava/lang/Object;
    move-result-object v0
    check-cast v0, [Lr8/E1;
    return-object v0
.end method

.method public static c(Ljava/lang/String;)Lr8/E1;
    .registers 2
    const-class v0, Lr8/E1;
    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;
    move-result-object p0
    check-cast p0, Lr8/E1;
    return-object p0
.end method

.method public static count()I
    .registers 1
    sget-object v0, Lr8/E1;->a:[Lr8/E1;
    array-length v0, v0
    return v0
.end method
