.class final Lfx/kotlin/classes/Planet$EARTH;
.super Lfx/kotlin/classes/Planet;
.source "Classes.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/classes/Planet;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = "EARTH"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u000f\n\u0000\n\u0002\u0018\u0002\n\u0000\n\u0002\u0010\u000e*\u0001\u0000\u0008\u00ca\u0001\u0018\u00002\u00020\u0001J\u0008\u0010\u0002\u001a\u00020\u0003H\u0016"
    }
    d2 = {
        "fx/kotlin/classes/Planet.EARTH",
        "Lfx/kotlin/classes/Planet;",
        "label",
        ""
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
.method constructor <init>(Ljava/lang/String;I)V
    .registers 11
    .param p1, "$enum$name"    # Ljava/lang/String;
    .param p2, "$enum$ordinal"    # I
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()V"
        }
    .end annotation

    .line 35
    const-wide v5, 0x415854a700000000L    # 6378140.0

    const/4 v7, 0x0

    const-wide v3, 0x4513c5de6fc20c14L    # 5.976E24

    move-object v0, p0

    move-object v1, p1

    move v2, p2

    .end local p1    # "$enum$name":Ljava/lang/String;
    .end local p2    # "$enum$ordinal":I
    .local v1, "$enum$name":Ljava/lang/String;
    .local v2, "$enum$ordinal":I
    invoke-direct/range {v0 .. v7}, Lfx/kotlin/classes/Planet;-><init>(Ljava/lang/String;IDDLkotlin/jvm/internal/DefaultConstructorMarker;)V

    return-void
.end method


# virtual methods
.method public label()Ljava/lang/String;
    .registers 2

    .line 36
    const-string v0, "home"

    return-object v0
.end method
