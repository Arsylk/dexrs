.class public final enum Lr8/E3;
.super Ljava/lang/Enum;

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lr8/E3;",
        ">;"
    }
.end annotation

.field public static final enum a:Lr8/E3;

.field private static final synthetic b:[Lr8/E3;

.method static constructor <clinit>()V
    .registers 4
    new-instance v0, Lr8/E3;
    const-string v1, "ONE"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lr8/E3;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/E3;->a:Lr8/E3;
    const/4 v1, 0x1
    new-array v1, v1, [Lr8/E3;
    aput-object v0, v1, v2
    sput-object v1, Lr8/E3;->b:[Lr8/E3;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method
