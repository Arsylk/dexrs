.class public final Lfx/kotlin/objects/Registry;
.super Ljava/lang/Object;
.source "Objects.kt"

# interfaces
.implements Lfx/kotlin/objects/Factory;


# annotations
.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Object;",
        "Lfx/kotlin/objects/Factory<",
        "Ljava/lang/String;",
        ">;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u001c\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0010\u000e\n\u0002\u0008\u0003\n\u0002\u0010\u0008\n\u0002\u0008\u0002\n\u0002\u0018\u0002\u0008\u00c6\u0002\u0018\u00002\u0008\u0012\u0004\u0012\u00020\u00020\u0001B\t\u0008\u0002\u00a2\u0006\u0004\u0008\u0003\u0010\u0004J\u0010\u0010\u0007\u001a\u00020\u00022\u0006\u0010\u0008\u001a\u00020\u0006H\u0016J\u000c\u0010\u0005\u001a\u00020\u0006H\u0007b\u0002\u0008\tR\u000e\u0010\u0005\u001a\u00020\u0006X\u0082\u000e\u00a2\u0006\u0002\n\u0000"
    }
    d2 = {
        "Lfx/kotlin/objects/Registry;",
        "Lfx/kotlin/objects/Factory;",
        "",
        "<init>",
        "()V",
        "made",
        "",
        "make",
        "n",
        "Lkotlin/jvm/JvmStatic;"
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
.field public static final INSTANCE:Lfx/kotlin/objects/Registry;

.field private static made:I


# direct methods
.method static constructor <clinit>()V
    .registers 1

    new-instance v0, Lfx/kotlin/objects/Registry;

    invoke-direct {v0}, Lfx/kotlin/objects/Registry;-><init>()V

    sput-object v0, Lfx/kotlin/objects/Registry;->INSTANCE:Lfx/kotlin/objects/Registry;

    return-void
.end method

.method private constructor <init>()V
    .registers 1

    .line 111
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static final made()I
    .registers 1
    .annotation runtime Lkotlin/jvm/JvmStatic;
    .end annotation

    .line 120
    sget v0, Lfx/kotlin/objects/Registry;->made:I

    return v0
.end method


# virtual methods
.method public bridge synthetic make(I)Ljava/lang/Object;
    .registers 3
    .param p1, "n"    # I

    .line 111
    invoke-virtual {p0, p1}, Lfx/kotlin/objects/Registry;->make(I)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public make(I)Ljava/lang/String;
    .registers 4
    .param p1, "n"    # I

    .line 115
    sget v0, Lfx/kotlin/objects/Registry;->made:I

    add-int/2addr v0, p1

    sput v0, Lfx/kotlin/objects/Registry;->made:I

    .line 116
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    const-string v1, "r"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
