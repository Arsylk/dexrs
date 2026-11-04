.class public interface abstract annotation Lfx/java/annotations/Annotations$Inner;
.super Ljava/lang/Object;
.source "Annotations.java"

# interfaces
.implements Ljava/lang/annotation/Annotation;


# annotations
.annotation system Ldalvik/annotation/AnnotationDefault;
    value = .subannotation Lfx/java/annotations/Annotations$Inner;
        ids = {}
        name = "inner"
    .end subannotation
.end annotation

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/annotations/Annotations;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x2609
    name = "Inner"
.end annotation

.annotation runtime Ljava/lang/annotation/Retention;
    value = .enum Ljava/lang/annotation/RetentionPolicy;->RUNTIME:Ljava/lang/annotation/RetentionPolicy;
.end annotation


# virtual methods
.method public abstract ids()[I
.end method

.method public abstract name()Ljava/lang/String;
.end method
