.class public final Lfx/kotlin/objects/Token$Maker;
.super Ljava/lang/Object;
.source "Objects.kt"

# interfaces
.implements Lfx/kotlin/objects/Factory;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/objects/Token;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Maker"
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Object;",
        "Lfx/kotlin/objects/Factory<",
        "Lfx/kotlin/objects/Token;",
        ">;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u001c\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0003\n\u0002\u0018\u0002\n\u0002\u0008\u0002\n\u0002\u0010\u0008\u0008\u0086\u0003\u0018\u00002\u0008\u0012\u0004\u0012\u00020\u00020\u0001B\t\u0008\u0002\u00a2\u0006\u0004\u0008\u0003\u0010\u0004J\u0010\u0010\u0007\u001a\u00020\u00022\u0006\u0010\u0008\u001a\u00020\tH\u0016R\u0015\u0010\u0005\u001a\u00020\u00028\u0006X\u0087\u0004\u0092\u0002\u0002\u0008\u0006\u00a2\u0006\u0002\n\u0000"
    }
    d2 = {
        "Lfx/kotlin/objects/Token$Maker;",
        "Lfx/kotlin/objects/Factory;",
        "Lfx/kotlin/objects/Token;",
        "<init>",
        "()V",
        "EMPTY",
        "Lkotlin/jvm/JvmField;",
        "make",
        "n",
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
.method private constructor <init>()V
    .registers 1

    .line 81
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public synthetic constructor <init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V
    .registers 2

    invoke-direct {p0}, Lfx/kotlin/objects/Token$Maker;-><init>()V

    return-void
.end method


# virtual methods
.method public make(I)Lfx/kotlin/objects/Token;
    .registers 4
    .param p1, "n"    # I

    .line 85
    new-instance v0, Lfx/kotlin/objects/Token;

    const-string v1, "t"

    check-cast v1, Ljava/lang/CharSequence;

    invoke-static {v1, p1}, Lkotlin/text/StringsKt;->repeat(Ljava/lang/CharSequence;I)Ljava/lang/String;

    move-result-object v1

    invoke-direct {v0, v1}, Lfx/kotlin/objects/Token;-><init>(Ljava/lang/String;)V

    return-object v0
.end method

.method public bridge synthetic make(I)Ljava/lang/Object;
    .registers 3
    .param p1, "n"    # I

    .line 81
    invoke-virtual {p0, p1}, Lfx/kotlin/objects/Token$Maker;->make(I)Lfx/kotlin/objects/Token;

    move-result-object v0

    return-object v0
.end method
