.class public final Lfx/kotlin/objects/Token;
.super Ljava/lang/Object;
.source "Objects.kt"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/kotlin/objects/Token$Maker;
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0012\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u000e\n\u0002\u0008\u0005\u0018\u0000 \u00082\u00020\u0001:\u0001\u0008B\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007"
    }
    d2 = {
        "Lfx/kotlin/objects/Token;",
        "",
        "text",
        "",
        "<init>",
        "(Ljava/lang/String;)V",
        "getText",
        "()Ljava/lang/String;",
        "Maker"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# static fields
.field public static final EMPTY:Lfx/kotlin/objects/Token;

.field public static final Maker:Lfx/kotlin/objects/Token$Maker;


# instance fields
.field private final text:Ljava/lang/String;


# direct methods
.method static constructor <clinit>()V
    .registers 2

    new-instance v0, Lfx/kotlin/objects/Token$Maker;

    const/4 v1, 0x0

    invoke-direct {v0, v1}, Lfx/kotlin/objects/Token$Maker;-><init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V

    sput-object v0, Lfx/kotlin/objects/Token;->Maker:Lfx/kotlin/objects/Token$Maker;

    .line 83
    new-instance v0, Lfx/kotlin/objects/Token;

    const-string v1, ""

    invoke-direct {v0, v1}, Lfx/kotlin/objects/Token;-><init>(Ljava/lang/String;)V

    sput-object v0, Lfx/kotlin/objects/Token;->EMPTY:Lfx/kotlin/objects/Token;

    return-void
.end method

.method public constructor <init>(Ljava/lang/String;)V
    .registers 3
    .param p1, "text"    # Ljava/lang/String;

    const-string v0, "text"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 80
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/objects/Token;->text:Ljava/lang/String;

    return-void
.end method


# virtual methods
.method public final getText()Ljava/lang/String;
    .registers 2

    .line 80
    iget-object v0, p0, Lfx/kotlin/objects/Token;->text:Ljava/lang/String;

    return-object v0
.end method
