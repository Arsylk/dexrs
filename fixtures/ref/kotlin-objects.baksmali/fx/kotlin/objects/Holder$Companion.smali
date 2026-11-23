.class public final Lfx/kotlin/objects/Holder$Companion;
.super Ljava/lang/Object;
.source "Objects.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/objects/Holder;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Companion"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000 \n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0002\u0008\u0003\n\u0002\u0010 \n\u0002\u0010\u000e\n\u0002\u0008\u0003\n\u0002\u0010\u000b\n\u0002\u0008\u0004\u0008\u0086\u0003\u0018\u00002\u00020\u0001B\t\u0008\u0002\u00a2\u0006\u0004\u0008\u0002\u0010\u0003R\u0017\u0010\u0004\u001a\u0008\u0012\u0004\u0012\u00020\u00060\u0005\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0007\u0010\u0008R\u001a\u0010\t\u001a\u00020\nX\u0086\u000e\u00a2\u0006\u000e\n\u0000\u001a\u0004\u0008\u000b\u0010\u000c\"\u0004\u0008\r\u0010\u000e"
    }
    d2 = {
        "Lfx/kotlin/objects/Holder$Companion;",
        "",
        "<init>",
        "()V",
        "names",
        "",
        "",
        "getNames",
        "()Ljava/util/List;",
        "initialised",
        "",
        "getInitialised",
        "()Z",
        "setInitialised",
        "(Z)V"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 125
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public synthetic constructor <init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V
    .registers 2

    invoke-direct {p0}, Lfx/kotlin/objects/Holder$Companion;-><init>()V

    return-void
.end method


# virtual methods
.method public final getInitialised()Z
    .registers 2

    .line 127
    # getter for: Lfx/kotlin/objects/Holder;->initialised:Z
    invoke-static {}, Lfx/kotlin/objects/Holder;->access$getInitialised$cp()Z

    move-result v0

    return v0
.end method

.method public final getNames()Ljava/util/List;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation

    .line 126
    # getter for: Lfx/kotlin/objects/Holder;->names:Ljava/util/List;
    invoke-static {}, Lfx/kotlin/objects/Holder;->access$getNames$cp()Ljava/util/List;

    move-result-object v0

    return-object v0
.end method

.method public final setInitialised(Z)V
    .registers 2
    .param p1, "<set-?>"    # Z

    .line 127
    invoke-static {p1}, Lfx/kotlin/objects/Holder;->access$setInitialised$cp(Z)V

    return-void
.end method
