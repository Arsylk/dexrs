.class public abstract enum Ln/Col;
.super Ljava/lang/Enum;

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Ln/Col;",
        ">;"
    }
.end annotation

.field public static final synthetic V:[Ln/Col;
.field public static final enum RED:Ln/Col$1;

.method static constructor <clinit>()V
    .registers 4
    new-instance v0, Ln/Col$1;
    const-string v1, "RED"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Ln/Col$1;-><init>(Ljava/lang/String;I)V
    sput-object v0, Ln/Col;->RED:Ln/Col$1;
    const/4 v1, 0x1
    new-array v1, v1, [Ln/Col;
    aput-object v0, v1, v2
    sput-object v1, Ln/Col;->V:[Ln/Col;
    return-void
.end method

.method constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public static values()[Ln/Col;
    .registers 1
    sget-object v0, Ln/Col;->V:[Ln/Col;
    invoke-virtual {v0}, [Ln/Col;->clone()Ljava/lang/Object;
    move-result-object v0
    check-cast v0, [Ln/Col;
    return-object v0
.end method

.method public static valueOf(Ljava/lang/String;)Ln/Col;
    .registers 2
    const-class v0, Ln/Col;
    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;
    move-result-object v0
    check-cast v0, Ln/Col;
    return-object v0
.end method

.method public abstract size()I
.end method
