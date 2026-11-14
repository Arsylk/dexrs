.class public final Lri/Target;
.super Ljava/lang/Object;
.source "Target.java"


# static fields
.field public static final K:I


# direct methods
.method static constructor <clinit>()V
    .registers 1

    .line 7
    const/4 v0, 0x1

    invoke-static {v0}, Lri/Use;->mark(I)I

    move-result v0

    sput v0, Lri/Target;->K:I

    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 5
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public value()I
    .registers 2

    .line 11
    const/4 v0, 0x7

    return v0
.end method
