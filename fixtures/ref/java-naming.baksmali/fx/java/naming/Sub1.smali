.class Lfx/java/naming/Sub1;
.super Lfx/java/naming/Base1;
.source "Members.java"


# direct methods
.method constructor <init>()V
    .registers 1

    .line 79
    invoke-direct {p0}, Lfx/java/naming/Base1;-><init>()V

    return-void
.end method


# virtual methods
.method a()I
    .registers 2

    .line 82
    iget v0, p0, Lfx/java/naming/Sub1;->count:I

    add-int/lit8 v0, v0, 0x1

    return v0
.end method
