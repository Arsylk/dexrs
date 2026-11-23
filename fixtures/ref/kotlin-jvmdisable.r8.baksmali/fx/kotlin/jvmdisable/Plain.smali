.class public final Lfx/kotlin/jvmdisable/Plain;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lfx/kotlin/jvmdisable/Formatter;
.implements Lfx/kotlin/jvmdisable/Left;


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0010\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0002\u0018\u00002\u00020\u00012\u00020\u0002B\u0007\u00a2\u0006\u0004\u0008\u0003\u0010\u0004"
    }
    d2 = {
        "Lfx/kotlin/jvmdisable/Plain;",
        "Lfx/kotlin/jvmdisable/Formatter;",
        "Lfx/kotlin/jvmdisable/Left;",
        "<init>",
        "()V"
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
.method public constructor <init>()V
    .registers 1

    .line 68
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public bridge depth()I
    .registers 1

    .line 68
    invoke-static {p0}, Lfx/kotlin/jvmdisable/Left$DefaultImpls;->depth(Lfx/kotlin/jvmdisable/Left;)I

    move-result p0

    return p0
.end method

.method public bridge format(IILjava/lang/String;)Ljava/lang/String;
    .registers 4

    .line 68
    invoke-static {p0, p1, p2, p3}, Lfx/kotlin/jvmdisable/Formatter$DefaultImpls;->format(Lfx/kotlin/jvmdisable/Formatter;IILjava/lang/String;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public bridge side()Ljava/lang/String;
    .registers 1

    .line 68
    invoke-static {p0}, Lfx/kotlin/jvmdisable/Left$DefaultImpls;->side(Lfx/kotlin/jvmdisable/Left;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
