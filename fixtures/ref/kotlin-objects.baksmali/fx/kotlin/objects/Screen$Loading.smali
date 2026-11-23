.class public final Lfx/kotlin/objects/Screen$Loading;
.super Ljava/lang/Object;
.source "Objects.kt"

# interfaces
.implements Lfx/kotlin/objects/Screen;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/objects/Screen;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Loading"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\"\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0003\n\u0002\u0010\u000b\n\u0000\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0000\n\u0002\u0010\u000e\u0008\u00c6\n\u0018\u00002\u00020\u0001B\t\u0008\u0002\u00a2\u0006\u0004\u0008\u0002\u0010\u0003J\u0014\u0010\u0004\u001a\u00020\u00052\u0008\u0010\u0006\u001a\u0004\u0018\u00010\u0007H\u00d6\u0083\u0004J\n\u0010\u0008\u001a\u00020\tH\u00d6\u0081\u0004J\n\u0010\n\u001a\u00020\u000bH\u00d6\u0081\u0004"
    }
    d2 = {
        "Lfx/kotlin/objects/Screen$Loading;",
        "Lfx/kotlin/objects/Screen;",
        "<init>",
        "()V",
        "equals",
        "",
        "other",
        "",
        "hashCode",
        "",
        "toString",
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


# static fields
.field public static final INSTANCE:Lfx/kotlin/objects/Screen$Loading;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    new-instance v0, Lfx/kotlin/objects/Screen$Loading;

    invoke-direct {v0}, Lfx/kotlin/objects/Screen$Loading;-><init>()V

    sput-object v0, Lfx/kotlin/objects/Screen$Loading;->INSTANCE:Lfx/kotlin/objects/Screen$Loading;

    return-void
.end method

.method private constructor <init>()V
    .registers 1

    .line 8
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public equals(Ljava/lang/Object;)Z
    .registers 4

    const/4 v0, 0x1

    if-ne p0, p1, :cond_0

    return v0

    :cond_0
    instance-of v1, p1, Lfx/kotlin/objects/Screen$Loading;

    if-nez v1, :cond_1

    const/4 v0, 0x0

    return v0

    :cond_1
    move-object v1, p1

    check-cast v1, Lfx/kotlin/objects/Screen$Loading;

    return v0
.end method

.method public hashCode()I
    .registers 2

    const v0, -0x71a506bb

    return v0
.end method

.method public toString()Ljava/lang/String;
    .registers 2

    const-string v0, "Loading"

    return-object v0
.end method
