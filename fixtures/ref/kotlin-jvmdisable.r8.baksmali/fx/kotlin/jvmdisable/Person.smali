.class public final Lfx/kotlin/jvmdisable/Person;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lfx/kotlin/jvmdisable/Loud;


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0012\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0000\n\u0002\u0010\u000e\n\u0002\u0008\u0004\u0018\u00002\u00020\u0001B\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005R\u0014\u0010\u0002\u001a\u00020\u0003X\u0096\u0004\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007"
    }
    d2 = {
        "Lfx/kotlin/jvmdisable/Person;",
        "Lfx/kotlin/jvmdisable/Loud;",
        "name",
        "",
        "<init>",
        "(Ljava/lang/String;)V",
        "getName",
        "()Ljava/lang/String;"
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
.field private final name:Ljava/lang/String;


# direct methods
.method public constructor <init>(Ljava/lang/String;)V
    .registers 2

    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 57
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/jvmdisable/Person;->name:Ljava/lang/String;

    return-void
.end method


# virtual methods
.method public getName()Ljava/lang/String;
    .registers 1

    .line 57
    iget-object p0, p0, Lfx/kotlin/jvmdisable/Person;->name:Ljava/lang/String;

    return-object p0
.end method

.method public bridge getTitle()Ljava/lang/String;
    .registers 1

    .line 57
    invoke-static {p0}, Lfx/kotlin/jvmdisable/Loud$DefaultImpls;->getTitle(Lfx/kotlin/jvmdisable/Loud;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public bridge greet(Ljava/lang/String;)Ljava/lang/String;
    .registers 2

    .line 57
    invoke-static {p0, p1}, Lfx/kotlin/jvmdisable/Loud$DefaultImpls;->greet(Lfx/kotlin/jvmdisable/Loud;Ljava/lang/String;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public bridge shout()Ljava/lang/String;
    .registers 1

    .line 57
    invoke-static {p0}, Lfx/kotlin/jvmdisable/Loud$DefaultImpls;->shout(Lfx/kotlin/jvmdisable/Loud;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
