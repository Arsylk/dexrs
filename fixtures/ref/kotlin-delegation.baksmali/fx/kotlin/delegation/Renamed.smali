.class public final Lfx/kotlin/delegation/Renamed;
.super Ljava/lang/Object;
.source "Delegation.kt"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u001c\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0002\u0008\u0003\n\u0002\u0010\u000e\n\u0002\u0008\u000b\n\u0002\u0018\u0002\n\u0002\u0008\u0002\u0018\u00002\u00020\u0001B\u0007\u00a2\u0006\u0004\u0008\u0002\u0010\u0003R\u001a\u0010\u0004\u001a\u00020\u0005X\u0086\u000e\u00a2\u0006\u000e\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007\"\u0004\u0008\u0008\u0010\tR?\u0010\u000b\u001a\u00020\u00052\u0006\u0010\n\u001a\u00020\u00058F@FX\u0087\u008e\u0002r\u000c\u0008\u0011\u0012\u0008\u0008\u0012\u0012\u0004\u0008\u0008(\u0013\u00a2\u0006\u0018\u0012\u0004\u0008\u000c\u0010\u0003\u001a\u0004\u0008\u000f\u0010\u0007\"\u0004\u0008\u0010\u0010\t*\u0004\u0008\r\u0010\u000e"
    }
    d2 = {
        "Lfx/kotlin/delegation/Renamed;",
        "",
        "<init>",
        "()V",
        "newName",
        "",
        "getNewName",
        "()Ljava/lang/String;",
        "setNewName",
        "(Ljava/lang/String;)V",
        "<set-?>",
        "oldName",
        "getOldName$annotations",
        "getOldName$delegate",
        "(Lfx/kotlin/delegation/Renamed;)Ljava/lang/Object;",
        "getOldName",
        "setOldName",
        "Lkotlin/Deprecated;",
        "message",
        "use newName"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# instance fields
.field private newName:Ljava/lang/String;


# direct methods
.method public constructor <init>()V
    .registers 2

    .line 80
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 81
    const-string v0, "new"

    iput-object v0, p0, Lfx/kotlin/delegation/Renamed;->newName:Ljava/lang/String;

    .line 84
    nop

    .line 80
    return-void
.end method

.method public static synthetic getOldName$annotations()V
    .registers 0
    .annotation runtime Lkotlin/Deprecated;
        message = "use newName"
    .end annotation

    return-void
.end method

.method private static getOldName$delegate(Lfx/kotlin/delegation/Renamed;)Ljava/lang/Object;
    .registers 7
    .param p0, "<this>"    # Lfx/kotlin/delegation/Renamed;

    .line 84
    new-instance v0, Lkotlin/jvm/internal/MutablePropertyReference0Impl;

    const-string v4, "getNewName()Ljava/lang/String;"

    const/4 v5, 0x0

    const-class v2, Lfx/kotlin/delegation/Renamed;

    const-string v3, "newName"

    move-object v1, p0

    .end local p0    # "<this>":Lfx/kotlin/delegation/Renamed;
    .local v1, "<this>":Lfx/kotlin/delegation/Renamed;
    invoke-direct/range {v0 .. v5}, Lkotlin/jvm/internal/MutablePropertyReference0Impl;-><init>(Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;Ljava/lang/String;I)V

    return-object v0
.end method


# virtual methods
.method public final getNewName()Ljava/lang/String;
    .registers 2

    .line 81
    iget-object v0, p0, Lfx/kotlin/delegation/Renamed;->newName:Ljava/lang/String;

    return-object v0
.end method

.method public final getOldName()Ljava/lang/String;
    .registers 2

    .line 84
    iget-object v0, p0, Lfx/kotlin/delegation/Renamed;->newName:Ljava/lang/String;

    return-object v0
.end method

.method public final setNewName(Ljava/lang/String;)V
    .registers 3
    .param p1, "<set-?>"    # Ljava/lang/String;

    const-string v0, "<set-?>"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 81
    iput-object p1, p0, Lfx/kotlin/delegation/Renamed;->newName:Ljava/lang/String;

    return-void
.end method

.method public final setOldName(Ljava/lang/String;)V
    .registers 3
    .param p1, "<set-?>"    # Ljava/lang/String;

    const-string v0, "<set-?>"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 84
    iput-object p1, p0, Lfx/kotlin/delegation/Renamed;->newName:Ljava/lang/String;

    return-void
.end method
